//! Pure geometry/gesture rules, tested on every host. All coordinates are physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point(pub i32, pub i32);

#[derive(Clone, Copy)]
pub struct Press {
    pub start: Point,
    pub ctrl_at_press: bool,
    pub threshold: Point,
    pub dpi: u32,
}

impl Press {
    // Ctrl may be pressed after Explorer has already started the drag. Never
    // trigger twice: the caller consumes this press before showing the target.
    pub fn triggered(self, pos: Point, ctrl_now: bool) -> bool {
        (self.ctrl_at_press || ctrl_now)
            && (self.start.0.abs_diff(pos.0) > self.threshold.0 as u32
                || self.start.1.abs_diff(pos.1) > self.threshold.1 as u32)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ring {
    pub center: Point,
    pub radius: i32,
}

impl Ring {
    pub fn at(cursor: Point, dpi: u32, work: Option<(Point, Point)>) -> Self {
        let radius = (104 * dpi.clamp(72, 768) as i32 + 48) / 96;
        let mut center = cursor;
        // Nudge the target into view near edges, but keep the initial pointer
        // inside the cancel area even in a corner. No accidental edge drops.
        if let Some((Point(x0, y0), Point(x1, y1))) = work {
            let inset = radius / 4;
            let adjust = |value: i32, min: i32, max: i32| {
                value
                    .clamp(min + radius, (max - radius).max(min + radius))
                    .clamp(value - inset, value + inset)
            };
            center = Point(adjust(cursor.0, x0, x1), adjust(cursor.1, y0, y1));
        }
        Self { center, radius }
    }

    pub fn inner(self) -> i32 {
        self.radius * 9 / 20
    }

    pub fn accepts(self, pos: Point) -> bool {
        // Screen coordinates can be negative. Check the bounds before squaring.
        let dx = pos.0.abs_diff(self.center.0);
        let dy = pos.1.abs_diff(self.center.1);
        let radius = self.radius as u32;
        if dx >= radius || dy >= radius {
            return false;
        }
        let distance = dx * dx + dy * dy;
        ((self.inner() as u32).pow(2)..radius.pow(2)).contains(&distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(ctrl: bool) -> Press {
        Press {
            start: Point(6, 8),
            ctrl_at_press: ctrl,
            threshold: Point(4, 4),
            dpi: 96,
        }
    }

    #[test]
    fn threshold_is_strict_and_axis_aligned() {
        assert!(!press(true).triggered(Point(10, 12), true));
        assert!(!press(true).triggered(Point(2, 4), true));
        assert!(press(true).triggered(Point(11, 8), true));
        assert!(press(true).triggered(Point(6, 3), true));
    }

    #[test]
    fn ordinary_drag_stays_ordinary_unless_ctrl_is_pressed() {
        assert!(!press(false).triggered(Point(100, 0), false));
        assert!(press(false).triggered(Point(100, 0), true));
        assert!(press(true).triggered(Point(100, 0), false));
    }

    #[test]
    fn drop_only_on_ring_at_multiple_dpi_values() {
        for dpi in [press(true).dpi, 120, 144, 192, 240, 288] {
            let c = Point(-320, -40);
            let ring = Ring::at(c, dpi, None);
            assert!(!ring.accepts(c));
            assert!(!ring.accepts(Point(c.0, c.1 + ring.inner() - 1)));
            assert!(ring.accepts(Point(c.0 + ring.inner(), c.1)));
            assert!(ring.accepts(Point(c.0 - ring.radius + 1, c.1)));
            assert!(!ring.accepts(Point(c.0, c.1 - ring.radius)));
            assert!(!ring.accepts(Point(i32::MAX, i32::MIN)));
        }
    }

    #[test]
    fn initial_release_cancels_even_in_monitor_corners() {
        let work = Some((Point(-1920, -240), Point(0, 840)));
        for x in [-1920, -1900, -960, -1] {
            for y in [-240, -120, 500, 839] {
                let pos = Point(x, y);
                assert!(!Ring::at(pos, 192, work).accepts(pos));
            }
        }
    }
}
