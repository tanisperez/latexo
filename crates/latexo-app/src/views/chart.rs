//! The chart of a lane, painted on a `canvas`: an area with one or two series, or two series
//! mirrored around a middle line, in the four styles of the settings. It only paints: the lines
//! come ready from `latexo_core::trace`, with values from 0 to 1 and no more points than pixels.

use gpui_kit::prelude::*;
use gpui_kit::*;
use latexo_core::trace::Run;

use crate::state::settings::ChartStyle;
use crate::theme::metrics::{
    CHART_BAR, CHART_COLUMNS, CHART_DOT_GAP, CHART_LINE, CHART_LINE_THIN, CHART_THRESHOLD_DASH,
};

/// The share of the height the highest value takes in an area chart.
pub const AREA_SPAN: f32 = 0.92;
/// Where each half of a mirrored chart starts and the share of the height it takes.
const MIRROR_UP: f32 = 0.495;
const MIRROR_DOWN: f32 = 0.505;
const MIRROR_SPAN: f32 = 0.45;
/// The opacity of the fills and of the second series.
const FILL: f32 = 0.17;
const FILL_SECOND: f32 = 0.10;
const LINE_SECOND: f32 = 0.60;
const BARS_SECOND: f32 = 0.50;
const FILL_EXCESS: f32 = 0.45;

/// Where a value falls in a chart, from the top, 0 to 1.
pub fn position(value: f32, half: Half) -> f32 {
    let value = value.clamp(0.0, 1.0);
    match half {
        Half::Whole => 1.0 - AREA_SPAN * value,
        Half::Up => MIRROR_UP - MIRROR_SPAN * value,
        Half::Down => MIRROR_DOWN + MIRROR_SPAN * value,
    }
}

/// The part of the chart a series is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Half {
    /// From the bottom up.
    Whole,
    /// From the middle up.
    Up,
    /// From the middle down.
    Down,
}

impl Half {
    /// Where its zero is.
    fn base(self) -> f32 {
        match self {
            Half::Whole => 1.0,
            Half::Up => MIRROR_UP,
            Half::Down => MIRROR_DOWN,
        }
    }
}

/// How many points a line needs over `width` pixels in `style`.
pub fn points_for(style: ChartStyle, width: f32) -> usize {
    match style {
        ChartStyle::Line | ChartStyle::Steps => (width / 2.0) as usize,
        ChartStyle::Bars | ChartStyle::Dots => CHART_COLUMNS.min((width / 4.0) as usize),
    }
    .max(8)
}

/// One lane's chart.
pub struct Plot {
    /// The main series.
    pub first: Vec<Run>,
    /// The second one: over the first, already added to it, or mirrored under it.
    pub second: Vec<Run>,
    /// Whether the second series goes down from the middle.
    pub mirrored: bool,
    /// The color of the lane.
    pub color: Hsla,
    /// The color of the middle line.
    pub rule: Hsla,
    /// The style of the settings.
    pub style: ChartStyle,
    /// A dashed line at a value, in its color; the area over it is filled with it.
    pub threshold: Option<(f32, Hsla)>,
}

impl IntoElement for Plot {
    type Element = Canvas<()>;

    fn into_element(self) -> Self::Element {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    self.paint(bounds, window)
                });
            },
        )
        .size_full()
    }
}

impl Plot {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        if bounds.size.width < px(4.0) || bounds.size.height < px(4.0) {
            return;
        }
        let (first, second) = if self.mirrored {
            (Half::Up, Half::Down)
        } else {
            (Half::Whole, Half::Whole)
        };
        if self.mirrored {
            let middle = bounds.origin.y + (bounds.size.height * 0.5).floor();
            window.paint_quad(fill(
                Bounds::new(
                    point(bounds.origin.x, middle),
                    size(bounds.size.width, px(1.0)),
                ),
                self.rule,
            ));
        }
        match self.style {
            ChartStyle::Line | ChartStyle::Steps => {
                self.paint_line(&self.second, second, true, bounds, window);
                self.paint_line(&self.first, first, false, bounds, window);
                self.paint_excess(first, bounds, window);
            }
            ChartStyle::Bars | ChartStyle::Dots => {
                self.paint_columns(&self.second, second, true, bounds, window);
                self.paint_columns(&self.first, first, false, bounds, window);
            }
        }
        if let Some((value, color)) = self.threshold {
            let y = bounds.origin.y + bounds.size.height * position(value, first);
            let [dash, gap] = CHART_THRESHOLD_DASH;
            let mut builder =
                PathBuilder::stroke(px(CHART_LINE_THIN)).dash_array(&[px(dash), px(gap)]);
            builder.move_to(point(bounds.origin.x, y));
            builder.line_to(point(bounds.origin.x + bounds.size.width, y));
            if let Ok(path) = builder.build() {
                window.paint_path(path, color);
            }
        }
    }

    fn paint_line(
        &self,
        runs: &[Run],
        half: Half,
        second: bool,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let base = bounds.origin.y + bounds.size.height * half.base();
        let (area, line, width) = if second {
            (FILL_SECOND, LINE_SECOND, CHART_LINE_THIN)
        } else {
            (FILL, 1.0, CHART_LINE)
        };
        for run in runs {
            let points = self.points(run, half, bounds);
            if let Some(path) = filled(&points, base) {
                window.paint_path(path, self.color.opacity(area));
            }
            if let Some(path) = stroked(&points, width) {
                window.paint_path(path, self.color.opacity(line));
            }
        }
    }

    /// The part of the main series over the threshold, filled in its color.
    fn paint_excess(&self, half: Half, bounds: Bounds<Pixels>, window: &mut Window) {
        let Some((limit, color)) = self.threshold else {
            return;
        };
        let base = bounds.origin.y + bounds.size.height * position(limit, half);
        for run in &self.first {
            for part in run.split(|(_, value)| *value <= limit) {
                if let Some(path) = filled(&self.points(part, half, bounds), base) {
                    window.paint_path(path, color.opacity(FILL_EXCESS));
                }
            }
        }
    }

    fn points(&self, run: &[(f32, f32)], half: Half, bounds: Bounds<Pixels>) -> Vec<Point<Pixels>> {
        let steps = self.style == ChartStyle::Steps;
        let mut points: Vec<Point<Pixels>> = Vec::with_capacity(run.len() * 2);
        for (x, value) in run {
            let next = point(
                bounds.origin.x + bounds.size.width * *x,
                bounds.origin.y + bounds.size.height * position(*value, half),
            );
            if let Some(last) = points.last().copied().filter(|_| steps) {
                points.push(point(next.x, last.y));
            }
            points.push(next);
        }
        points
    }

    /// One bar, or one column of dots, per point.
    fn paint_columns(
        &self,
        runs: &[Run],
        half: Half,
        second: bool,
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let height = f32::from(bounds.size.height);
        let base = half.base() * height;
        let color = self.color.opacity(if second { BARS_SECOND } else { 1.0 });
        let step = runs
            .iter()
            .flat_map(|run| run.windows(2))
            .map(|pair| pair[1].0 - pair[0].0)
            .fold(1.0, f32::min);
        let width = CHART_BAR.min(f32::from(bounds.size.width) * step * 0.8);
        let mut quad = |x: f32, top: f32, bottom: f32, color: Hsla| {
            window.paint_quad(fill(
                Bounds::new(
                    bounds.origin + point(px(x), px(top)),
                    size(px(width), px(bottom - top)),
                ),
                color,
            ));
        };
        for (x, value) in runs.iter().flatten() {
            let color = match self.threshold {
                Some((limit, over)) if !second && *value > limit => over,
                _ => color,
            };
            let x = (x * f32::from(bounds.size.width) - width).round();
            let end = position(*value, half) * height;
            let (top, bottom) = (end.min(base), end.max(base));
            // A value of zero still shows that it was read.
            if self.style == ChartStyle::Bars || bottom - top < CHART_BAR {
                quad(x, top.min(bottom - 1.0), bottom, color);
                continue;
            }
            let pitch = CHART_BAR + CHART_DOT_GAP;
            for step in 0..((bottom - top) / pitch).ceil() as usize {
                let offset = step as f32 * pitch;
                if half == Half::Down {
                    quad(x, top + offset, top + offset + CHART_BAR, color);
                } else {
                    quad(x, bottom - offset - CHART_BAR, bottom - offset, color);
                }
            }
        }
    }
}

fn stroked(points: &[Point<Pixels>], width: f32) -> Option<Path> {
    let (first, rest) = points.split_first().filter(|(_, rest)| !rest.is_empty())?;
    let mut builder = PathBuilder::stroke(px(width));
    builder.move_to(*first);
    for point in rest {
        builder.line_to(*point);
    }
    builder.build().ok()
}

fn filled(points: &[Point<Pixels>], base: Pixels) -> Option<Path> {
    let (first, last) = (points.first()?, points.last()?);
    if points.len() < 2 {
        return None;
    }
    let mut builder = PathBuilder::fill();
    builder.move_to(point(first.x, base));
    for point in points {
        builder.line_to(*point);
    }
    builder.line_to(point(last.x, base));
    builder.close();
    builder.build().ok()
}

#[cfg(test)]
mod tests {
    use super::{Half, points_for, position};
    use crate::state::settings::ChartStyle;
    use pretty_assertions::assert_eq;

    #[test]
    fn values_are_placed_from_the_base_of_their_half() {
        assert_eq!(position(0.0, Half::Whole), 1.0);
        assert!((position(1.0, Half::Whole) - 0.08).abs() < 1e-6);
        assert_eq!(position(5.0, Half::Whole), position(1.0, Half::Whole));
        assert!(position(1.0, Half::Up) < position(0.0, Half::Up));
        assert!(position(1.0, Half::Down) > position(0.0, Half::Down));
    }

    #[test]
    fn a_line_has_no_more_points_than_pixels() {
        assert_eq!(points_for(ChartStyle::Line, 1000.0), 500);
        assert_eq!(points_for(ChartStyle::Bars, 1000.0), 124);
        assert_eq!(points_for(ChartStyle::Bars, 80.0), 20);
        assert_eq!(points_for(ChartStyle::Line, 0.0), 8);
    }
}
