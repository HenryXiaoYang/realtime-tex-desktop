// Where the rest of a page goes while a paragraph on it is edited: what is below makes room at once,
// and what the full pass has to place waits for it.

/// A temporary vertical shift applied to content below a live-edited paragraph that grew or
/// shrank before the background full pass finishes re-paginating the page.
#[derive(Clone, Debug, PartialEq)]
pub struct ReflowShift {
    /// Page-space baseline (sp) below which items shift.
    pub after_y: f64,
    /// Top (sp) of what stays in place at the foot of the column: footnotes, the page number.
    pub foot_y: f64,
    /// Bottom (sp) of the edited paragraph as it is now.
    pub live_y: f64,
    /// Horizontal span (sp) of the edited paragraph's column, so multi-column pages stay independent.
    pub col_x0: f64,
    pub col_x1: f64,
    /// Vertical delta in sp (`> 0` pushes down, `< 0` pulls up).
    pub dy: f64,
}

impl ReflowShift {
    fn in_column(&self, x0: f64, x1: f64) -> bool {
        const COL_PAD: f64 = 2.0 * 65536.0;
        x1 >= self.col_x0 - COL_PAD && x0 <= self.col_x1 + COL_PAD
    }

    /// Whether it moves an item spanning `[x0, x1]` at page-space `y`.
    fn moves(&self, x0: f64, x1: f64, y: f64) -> bool {
        y > self.after_y && y < self.foot_y && self.in_column(x0, x1)
    }
}

/// Cumulative vertical reflow shift (sp) for an item spanning `[x0, x1]` at page-space `y`.
pub fn reflow_dy(shifts: &[ReflowShift], x0: f64, x1: f64, y: f64) -> f64 {
    shifts
        .iter()
        .filter(|s| s.moves(x0, x1, y))
        .map(|s| s.dy)
        .sum()
}

/// Whether an item at `y`, from `top` to `bottom`, waits undrawn for the full pass: pushed over the
/// foot of its column, or at the foot where the edited paragraph itself has grown over it.
pub fn waits(shifts: &[ReflowShift], [x0, x1]: [f64; 2], y: f64, top: f64, bottom: f64) -> bool {
    let dy = reflow_dy(shifts, x0, x1, y);
    shifts.iter().any(|s| {
        (dy > 0.0 && s.moves(x0, x1, y) && bottom + dy > s.foot_y)
            || (y >= s.foot_y && top < s.live_y && s.in_column(x0, x1))
    })
}
