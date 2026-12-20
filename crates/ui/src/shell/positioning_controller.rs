//! GPUI 事件与每屏位置记忆；原生变更一律在退出 App 借用后执行。

#[cfg(any(target_os = "macos", test))]
use super::positioning;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use super::visibility;
use super::{AppShell, config::LogicalSize, positioning_native};
#[cfg(target_os = "macos")]
use crate::accessibility;
#[cfg(any(target_os = "macos", test))]
use crate::theme_system::{easing, tokens::motion};
use gpui::{AsyncApp, Context, Subscription, Window, WindowHandle};
use std::time::{Duration, Instant};

const SAVE_DELAY: Duration = Duration::from_millis(160);
#[cfg(any(target_os = "macos", test))]
const RESIZE_DURATION: Duration = Duration::from_millis(motion::DURATION_NORMAL as u64);

pub(super) fn observe(window: &mut Window, cx: &Context<AppShell>) -> [Subscription; 2] {
    let bounds = cx.observe_window_bounds(window, |shell, window, cx| {
        // 连续移动时只推迟截止时间，复用同一个任务，避免每次位置事件都重建定时器。
        let deadline = Instant::now() + SAVE_DELAY;
        if let Some((pending, _)) = &mut shell.pending_position_save {
            *pending = deadline;
            return;
        }
        let handle = window.window_handle().downcast::<AppShell>().unwrap();
        let task = cx.spawn(async move |_, cx| {
            let mut delay = SAVE_DELAY;
            loop {
                cx.background_executor().timer(delay).await;
                let remaining = handle.update(cx, |shell, window, _| {
                    let (deadline, _) = shell.pending_position_save.as_ref()?;
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if !remaining.is_zero() {
                        return Some(remaining);
                    }
                    shell.pending_position_save = None;
                    save_current(shell, window);
                    None
                });
                let Ok(Some(next)) = remaining else { break };
                delay = next;
            }
        });
        shell.pending_position_save = Some((deadline, task));
    });
    let activation = cx.observe_window_activation(window, |shell, window, _cx| {
        if window.is_window_active() {
            #[cfg(target_os = "windows")]
            {
                shell.pending_deactivation_hide = None;
            }
        } else {
            shell.pending_position_save = None;
            save_current(shell, window);
            #[cfg(target_os = "windows")]
            {
                // A Buddy popup has its own HWND. Yield before checking foreground state so
                // switching to that popup does not get mistaken for an external click.
                let handle = window.window_handle().downcast::<AppShell>().unwrap();
                let update_handle = handle;
                let hide_handle = handle;
                shell.pending_deactivation_hide = Some(_cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(30))
                        .await;
                    if !visibility::foreground_window_belongs_to_current_process() {
                        let _ = update_handle.update(cx, |_, window, cx| {
                            if !window.is_window_active()
                                && visibility::prepare(window)
                                    .and_then(|native| native.probe())
                                    .is_ok_and(|snapshot| snapshot.is_visible)
                            {
                                super::runtime::request_hide(hide_handle, cx);
                            }
                        });
                    }
                }));
            }
        }
    });
    [bounds, activation]
}

fn save_current(shell: &mut AppShell, window: &Window) {
    match positioning_native::prepare(window).and_then(|native| native.snapshot()) {
        Ok(snapshot) => shell.positions.save(&snapshot.screen, snapshot.rect.origin),
        Err(error) => log::warn!("保存窗口位置失败：{error}"),
    }
}

/// 在隐藏前立即保存，避免快速移动 / 隐藏早于防抖到期。
pub(super) fn save_before_hide(shell: &mut AppShell, window: &Window) {
    shell.pending_position_save = None;
    save_current(shell, window);
}

/// 页面尺寸来源仍为 sizing；随窗口帧按实际时间提交底边锚定的矩形。
pub(super) fn resize(
    shell: &mut AppShell,
    target: LogicalSize,
    window: &mut Window,
    cx: &mut Context<AppShell>,
) {
    #[cfg(target_os = "macos")]
    {
        // A hidden window may be resized while idle compaction is applied. Complete that
        // geometry immediately so the next hotkey does not wait for an invisible animation.
        // If the visibility probe is unavailable, keep the animated path as the safe default.
        let animate_resize = visibility::prepare(window)
            .and_then(|native| native.probe())
            .map(|snapshot| snapshot.is_visible)
            .unwrap_or(true);
        let prepared = positioning_native::prepare(window).and_then(|native| {
            let snapshot = native.snapshot()?;
            let size = positioning::Size {
                width: target.width as f64,
                height: target.height as f64,
            };
            let origin = positioning::bottom_anchored(snapshot.rect, size, &snapshot.screen);
            Ok((native, snapshot.rect, positioning::Rect { origin, size }))
        });
        match prepared {
            Ok((native, start, rect)) => {
                let handle = window.window_handle().downcast::<AppShell>().unwrap();
                // Include the first conversation layout in the animation's budget.
                let started = Instant::now();
                shell.pending_resize = Some(cx.spawn(async move |_, cx| {
                    if !animate_resize || accessibility::prefers_reduced_motion() {
                        if let Err(error) = native.set_rect(rect) {
                            log::error!("调整主窗口几何失败：{error}");
                        }
                        return;
                    }
                    loop {
                        let remaining = RESIZE_DURATION.saturating_sub(started.elapsed());
                        if !remaining.is_zero() {
                            let (ready, next_frame) = tokio::sync::oneshot::channel();
                            if handle
                                .update(cx, |_, window, _| {
                                    window.on_next_frame(move |_, _| {
                                        let _ = ready.send(());
                                    });
                                })
                                .is_err()
                            {
                                return;
                            }
                            // Hidden/occluded windows may stop producing frames. Still settle
                            // at the deadline so restore() cannot wait on an invisible animation.
                            tokio::select! {
                                result = next_frame => if result.is_err() { return; },
                                _ = cx.background_executor().timer(remaining) => {},
                            }
                        }
                        let elapsed = started.elapsed();
                        let current = resize_frame(start, rect, elapsed);
                        // AppKit synchronously calls back into GPUI on resize. Apply only after
                        // leaving handle.update, and skip missed samples instead of adding
                        // layout/render cost to a fixed delay after every step.
                        if let Err(error) = native.set_rect(current) {
                            log::error!("调整主窗口几何失败：{error}");
                            return;
                        }
                        if elapsed >= RESIZE_DURATION {
                            return;
                        }
                    }
                }));
            }
            Err(error) => log::error!("读取主窗口几何失败：{error}"),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (shell, cx);
        window.resize(target.to_gpui());
    }
}

#[cfg(any(target_os = "macos", test))]
fn resize_frame(
    from: positioning::Rect,
    to: positioning::Rect,
    elapsed: Duration,
) -> positioning::Rect {
    if elapsed >= RESIZE_DURATION {
        return to;
    }
    let progress = elapsed.as_secs_f32() / RESIZE_DURATION.as_secs_f32();
    interpolate_rect(
        from,
        to,
        easing::cubic_bezier(motion::EASE_STANDARD)(progress),
    )
}

#[cfg(any(target_os = "macos", test))]
fn interpolate_rect(
    from: positioning::Rect,
    to: positioning::Rect,
    amount: f32,
) -> positioning::Rect {
    let amount = amount.clamp(0.0, 1.0) as f64;
    positioning::Rect {
        origin: positioning::Point {
            x: from.origin.x + (to.origin.x - from.origin.x) * amount,
            y: from.origin.y + (to.origin.y - from.origin.y) * amount,
        },
        size: positioning::Size {
            width: from.size.width + (to.size.width - from.size.width) * amount,
            height: from.size.height + (to.size.height - from.size.height) * amount,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resize_catches_up_after_a_slow_frame() {
        let from = positioning::Rect::new(100.0, 500.0, 560.0, 60.0);
        let to = positioning::Rect::new(100.0, 60.0, 750.0, 500.0);
        assert_eq!(resize_frame(from, to, Duration::ZERO), from);
        // A delayed second frame advances directly to the elapsed-time position, without
        // replaying every missed step or extending the 200 ms animation.
        let delayed = resize_frame(from, to, RESIZE_DURATION / 2);
        assert!(delayed.size.height > 400.0);
        assert!((delayed.origin.y + delayed.size.height - 560.0).abs() < 1e-9);
        assert_eq!(resize_frame(from, to, RESIZE_DURATION), to);
        assert_eq!(resize_frame(from, to, RESIZE_DURATION * 3), to);
    }

    #[test]
    fn replacement_resize_starts_at_the_current_geometry() {
        let compact = positioning::Rect::new(100.0, 500.0, 560.0, 60.0);
        let expanded = positioning::Rect::new(100.0, 60.0, 750.0, 500.0);
        let current = resize_frame(compact, expanded, RESIZE_DURATION / 4);
        assert_eq!(resize_frame(current, compact, Duration::ZERO), current);
        assert_eq!(resize_frame(current, compact, RESIZE_DURATION), compact);
    }

    #[test]
    fn resize_interpolation_keeps_bottom_anchor() {
        let from = positioning::Rect::new(100.0, 300.0, 400.0, 200.0);
        let to = positioning::Rect::new(60.0, 100.0, 480.0, 400.0);
        let middle = interpolate_rect(from, to, 0.5);
        assert_eq!(
            middle.size,
            positioning::Size {
                width: 440.0,
                height: 300.0,
            }
        );
        assert_eq!(middle.origin, positioning::Point { x: 80.0, y: 200.0 });
        assert_eq!(middle.origin.y + middle.size.height, 500.0);
        assert_eq!(to.origin.y + to.size.height, 500.0);
    }
}

/// 热键跟随焦点屏幕；托盘调用可明确选择鼠标屏幕。读取发生在激活 Buddy 之前。
pub(super) async fn restore(
    handle: WindowHandle<AppShell>,
    focused: bool,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        // Idle reset can enqueue a page resize in this same hotkey turn. Finish it first,
        // otherwise restoration would use the old size and a later resize would move it again.
        let pending = handle
            .update(cx, |shell, _, _| shell.pending_resize.take())
            .map_err(|error| error.to_string())?;
        if let Some(pending) = pending {
            pending.await;
        }
        let (native, origin) = handle
            .update(cx, |shell, window, _| {
                let native = positioning_native::prepare(window)?;
                let snapshot = native.snapshot()?;
                let screen =
                    positioning_native::target_screen(focused, Some(&snapshot.screen.key))?;
                let origin = shell.positions.restore(&screen, snapshot.rect.size);
                Ok::<_, String>((native, origin))
            })
            .map_err(|error| error.to_string())??;
        native.move_to(origin)
    }
    #[cfg(target_os = "windows")]
    {
        // Windows native rectangles and monitor work areas use one physical desktop
        // coordinate system. Only move the HWND; its size is left to WM_DPICHANGED.
        let (native, origin) = handle
            .update(cx, |shell, window, _| {
                let native = positioning_native::prepare(window)?;
                let snapshot = native.snapshot()?;
                let screen =
                    positioning_native::target_screen(focused, Some(&snapshot.screen.key))?;
                let origin = shell.positions.restore(&screen, snapshot.rect.size);
                Ok::<_, String>((native, origin))
            })
            .map_err(|error| error.to_string())??;
        native.move_to(origin)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (handle, focused, cx);
        Ok(())
    }
}
