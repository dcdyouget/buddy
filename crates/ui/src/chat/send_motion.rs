//! 发送过渡只改变本次提交的消息行、等待提示和输入框。消息始终由原行绘制，
//! 不复制草稿或重新排版文字，虚拟列表重建行也不会重启动画。
use crate::theme_system::tokens::motion;
use gpui::{Pixels, px};
use std::{cell::Cell, time::Instant};

pub(super) struct SendMotion {
    message_id: String,
    started: Instant,
    cancelled: Cell<bool>,
    // 紧凑窗口展开时，先给第一条消息留出显示空间。
    opened_at: Cell<Option<f32>>,
    dock_height: Option<Pixels>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct DockFrame {
    pub height: Pixels,
    pub extra: Pixels,
    pub opacity: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct SendFrame {
    pub opacity: f32,
    pub rise: Pixels,
    pub inset: Pixels,
    pub pending_opacity: f32,
}

fn progress(elapsed: f32, duration: f32) -> f32 {
    (elapsed / duration).clamp(0., 1.)
}

fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

impl SendFrame {
    fn sample(ms: f32) -> Self {
        let remaining = 1. - ease_out(progress(ms, motion::SEND_RISE_MS));
        let pending = progress(
            ms - motion::SEND_PENDING_AT_MS,
            motion::SEND_PENDING_FADE_MS,
        );
        Self {
            opacity: motion::SEND_INITIAL_OPACITY
                + (1. - motion::SEND_INITIAL_OPACITY) * progress(ms, motion::SEND_FADE_MS),
            rise: px(motion::SEND_RISE * remaining),
            inset: px(motion::SEND_INSET * remaining),
            pending_opacity: pending * pending * (3. - 2. * pending),
        }
    }
}

impl SendMotion {
    pub fn new(message_id: String, dock_height: Option<Pixels>) -> Self {
        Self {
            message_id,
            started: Instant::now(),
            cancelled: Cell::new(false),
            opened_at: Cell::new(dock_height.map(|_| 0.)),
            dock_height,
        }
    }

    pub fn message_id(&self) -> &str {
        &self.message_id
    }

    pub fn cancel(&self) {
        self.cancelled.set(true);
    }

    fn elapsed(&self) -> Option<f32> {
        let ms = self.started.elapsed().as_secs_f32() * 1000.;
        if self.cancelled.get() || ms >= motion::SEND_TOTAL_MS as f32 {
            return None;
        }
        if crate::accessibility::prefers_reduced_motion() {
            self.cancel();
            return None;
        }
        Some(ms)
    }

    /// 同一帧的气泡和等待提示共用一次采样。时间按实测帧间隔推进；
    /// 如果窗口被遮挡或首帧较慢，跳过错过的帧，不能在窗口恢复后补播。
    pub fn frame(&self, has_room: bool) -> Option<SendFrame> {
        self.frame_at(self.elapsed()?, has_room)
    }

    fn frame_at(&self, ms: f32, has_room: bool) -> Option<SendFrame> {
        let opened = match self.opened_at.get() {
            Some(start) => start,
            None if !has_room && ms < motion::SEND_OPEN_BUDGET_MS => {
                return Some(SendFrame {
                    opacity: 0.,
                    ..SendFrame::sample(0.)
                });
            }
            None => {
                let start = ms.min(motion::SEND_OPEN_BUDGET_MS);
                self.opened_at.set(Some(start));
                start
            }
        };
        let elapsed = ms - opened;
        (elapsed < motion::SEND_ROW_MS).then(|| SendFrame::sample(elapsed))
    }

    /// 只过渡空白输入框，下一条草稿和停止按钮随时可用。
    pub fn composer(&self, natural_height: Pixels) -> Option<DockFrame> {
        self.composer_at(self.elapsed()?, natural_height)
    }

    fn composer_at(&self, ms: f32, natural_height: Pixels) -> Option<DockFrame> {
        let t = progress(ms, motion::SEND_DOCK_MS);
        if t >= 1. {
            return None;
        }
        let start = self
            .dock_height
            .unwrap_or(natural_height)
            .max(natural_height);
        let opacity = ease_out(t);
        let extra = (start - natural_height) * (1. - opacity);
        Some(DockFrame {
            height: natural_height + extra,
            extra,
            opacity,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bubble_arrives_before_the_waiting_indicator() {
        let start = SendFrame::sample(0.);
        assert!(start.opacity > 0. && start.opacity < 1.);
        assert!(start.rise > px(0.) && start.inset > px(0.));
        let ready = SendFrame::sample(motion::SEND_FADE_MS);
        assert_eq!(ready.opacity, 1.);
        assert_eq!(ready.pending_opacity, 0.);
        let end = SendFrame::sample(motion::SEND_ROW_MS);
        assert_eq!((end.rise, end.inset), (px(0.), px(0.)));
        assert_eq!(end.pending_opacity, 1.);
    }

    #[test]
    fn entry_settles_without_reversing_or_overshooting() {
        let mut previous = SendFrame::sample(0.);
        for ms in 1..=motion::SEND_TOTAL_MS {
            let frame = SendFrame::sample(ms as f32);
            assert!(frame.opacity >= previous.opacity && frame.opacity <= 1.);
            assert!(
                frame.pending_opacity >= previous.pending_opacity && frame.pending_opacity <= 1.
            );
            assert!(frame.rise <= previous.rise && frame.rise >= px(0.));
            assert!(frame.inset <= previous.inset && frame.inset >= px(0.));
            previous = frame;
        }
    }

    #[test]
    fn first_send_uses_available_space_once_and_never_replays_after_a_stall() {
        let compact = SendMotion::new("first".into(), None);
        assert_eq!(compact.frame_at(18., false).unwrap().opacity, 0.);
        let opening = compact.frame_at(56., true).unwrap();
        assert_eq!(opening.opacity, motion::SEND_INITIAL_OPACITY);
        assert!(compact.frame_at(80., false).unwrap().opacity > opening.opacity);
        assert!(compact.frame_at(56. + motion::SEND_ROW_MS, true).is_none());
        let delayed = SendMotion::new("other".into(), None);
        assert!(
            delayed
                .frame_at(motion::SEND_TOTAL_MS as f32, true)
                .is_none()
        );
    }

    #[test]
    fn shrinking_the_draft_does_not_push_the_message_back_down() {
        let natural = px(42.);
        let motion = SendMotion::new("multiline".into(), Some(px(122.)));
        for i in 0..motion::SEND_DOCK_MS as u32 {
            let dock = motion.composer_at(i as f32, natural).unwrap();
            assert!((dock.height - dock.extra - natural).abs() < px(0.01));
        }
        assert!(motion.composer_at(motion::SEND_DOCK_MS, natural).is_none());
    }

    #[test]
    fn cancelling_releases_the_row_and_composer_together() {
        let motion = SendMotion::new("new".into(), Some(px(86.)));
        motion.cancel();
        assert!(motion.frame(true).is_none());
        assert!(motion.composer(px(42.)).is_none());
    }
}
