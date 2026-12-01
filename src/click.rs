//! Nhận ra thao tác bôi đen từ chuỗi nhấn/nhả chuột: kéo hoặc nhấp đúp/ba.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Drag,
    Multi,
}

pub struct ClickDetector {
    drag_px: f64,
    multi_ms: f64,
    multi_px: f64,
    px: f64,
    py: f64,
    last: Option<(f64, f64, f64)>,
    clicks: u32,
}

impl Default for ClickDetector {
    fn default() -> Self {
        Self::new(8.0, 450.0, 6.0)
    }
}

impl ClickDetector {
    pub fn new(drag_px: f64, multi_ms: f64, multi_px: f64) -> Self {
        Self { drag_px, multi_ms, multi_px, px: 0.0, py: 0.0, last: None, clicks: 0 }
    }

    pub fn press(&mut self, x: f64, y: f64, _t: f64) {
        self.px = x;
        self.py = y;
    }

    /// `t` tính bằng giây. Trả về Some(Drag) / Some(Multi) hoặc None.
    pub fn release(&mut self, x: f64, y: f64, t: f64) -> Option<Gesture> {
        if ((x - self.px).powi(2) + (y - self.py).powi(2)).sqrt() >= self.drag_px {
            self.clicks = 0;
            self.last = None;
            return Some(Gesture::Drag);
        }
        match self.last {
            Some((lx, ly, lt))
                if t - lt <= self.multi_ms / 1000.0
                    && ((x - lx).powi(2) + (y - ly).powi(2)).sqrt() <= self.multi_px =>
            {
                self.clicks += 1
            }
            _ => self.clicks = 1,
        }
        self.last = Some((x, y, t));
        if self.clicks >= 2 { Some(Gesture::Multi) } else { None }
    }
}
