//! DXF export of the board outline and drill holes, for enclosure and
//! mechanical CAD.
//!
//! The file is ASCII DXF in the R12 dialect (`AC1009`), which every CAD tool
//! and viewer reads. Units are millimetres and Y points up, as in the model.
//! The outline is written as closed `LINE` loops on layer `BOARD_OUTLINE`;
//! each drilled hole (plated, non-plated and vias) is a `CIRCLE` on layer
//! `DRILL`.

use crate::drill::holes;
use easypro_core::geom::Point;
use easypro_core::library::Library;
use easypro_core::pcb::Pcb;
use std::fmt::Write;

const OUTLINE_LAYER: &str = "BOARD_OUTLINE";
const DRILL_LAYER: &str = "DRILL";

fn mm(nm: i64) -> String {
    let s = format!("{:.6}", nm as f64 / 1e6);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    match s {
        "" | "-0" => "0".into(),
        s => s.into(),
    }
}

fn pair(out: &mut String, code: u32, value: &str) {
    let _ = writeln!(out, "{code}\n{value}");
}

fn line(out: &mut String, a: Point, b: Point) {
    pair(out, 0, "LINE");
    pair(out, 8, OUTLINE_LAYER);
    pair(out, 10, &mm(a.x));
    pair(out, 20, &mm(a.y));
    pair(out, 30, "0");
    pair(out, 11, &mm(b.x));
    pair(out, 21, &mm(b.y));
    pair(out, 31, "0");
}

fn circle(out: &mut String, c: Point, diameter: i64) {
    pair(out, 0, "CIRCLE");
    pair(out, 8, DRILL_LAYER);
    pair(out, 10, &mm(c.x));
    pair(out, 20, &mm(c.y));
    pair(out, 30, "0");
    pair(out, 40, &mm(diameter / 2));
}

fn layer_entry(out: &mut String, name: &str, color: u32) {
    pair(out, 0, "LAYER");
    pair(out, 2, name);
    pair(out, 70, "0");
    pair(out, 62, &color.to_string());
    pair(out, 6, "CONTINUOUS");
}

/// Board outline plus drill holes as a DXF string.
///
/// Returns `None` when the board has no closed outline, because a DXF with
/// only holes would be easy to mistake for a finished mechanical drawing.
pub fn board_dxf(pcb: &Pcb, lib: &Library) -> Option<String> {
    let outline = pcb.outline()?;
    if outline.len() < 3 {
        return None;
    }
    let mut out = String::new();
    pair(&mut out, 0, "SECTION");
    pair(&mut out, 2, "HEADER");
    pair(&mut out, 9, "$ACADVER");
    pair(&mut out, 1, "AC1009");
    pair(&mut out, 9, "$INSUNITS");
    pair(&mut out, 70, "4");
    pair(&mut out, 0, "ENDSEC");

    pair(&mut out, 0, "SECTION");
    pair(&mut out, 2, "TABLES");
    pair(&mut out, 0, "TABLE");
    pair(&mut out, 2, "LTYPE");
    pair(&mut out, 70, "1");
    pair(&mut out, 0, "LTYPE");
    pair(&mut out, 2, "CONTINUOUS");
    pair(&mut out, 70, "0");
    pair(&mut out, 3, "Solid line");
    pair(&mut out, 72, "65");
    pair(&mut out, 73, "0");
    pair(&mut out, 40, "0");
    pair(&mut out, 0, "ENDTAB");
    pair(&mut out, 0, "TABLE");
    pair(&mut out, 2, "LAYER");
    pair(&mut out, 70, "2");
    layer_entry(&mut out, OUTLINE_LAYER, 7);
    layer_entry(&mut out, DRILL_LAYER, 1);
    pair(&mut out, 0, "ENDTAB");
    pair(&mut out, 0, "ENDSEC");

    pair(&mut out, 0, "SECTION");
    pair(&mut out, 2, "ENTITIES");
    for (i, a) in outline.iter().enumerate() {
        line(&mut out, *a, outline[(i + 1) % outline.len()]);
    }
    for plated in [true, false] {
        for (diameter, hits) in holes(pcb, lib, plated).tools {
            for h in hits {
                circle(&mut out, h, diameter);
            }
        }
    }
    pair(&mut out, 0, "ENDSEC");
    pair(&mut out, 0, "EOF");
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use easypro_core::examples::blinker;

    fn codes(dxf: &str) -> Vec<(u32, &str)> {
        let lines: Vec<&str> = dxf.lines().collect();
        assert_eq!(lines.len() % 2, 0, "group codes and values must pair up");
        lines
            .chunks(2)
            .map(|c| (c[0].trim().parse().expect("group code is an integer"), c[1]))
            .collect()
    }

    #[test]
    fn formats_millimetres_without_trailing_zeros() {
        assert_eq!(mm(1_500_000), "1.5");
        assert_eq!(mm(-250_000), "-0.25");
        assert_eq!(mm(0), "0");
        assert_eq!(mm(-0), "0");
        assert_eq!(mm(3), "0.000003");
    }

    #[test]
    fn blinker_outline_and_holes_are_written() {
        let p = blinker();
        let b = &p.boards[0].pcb;
        let dxf = board_dxf(b, &p.library).expect("the blinker has an outline");
        let c = codes(&dxf);
        assert_eq!(c.first(), Some(&(0, "SECTION")));
        assert_eq!(c.last(), Some(&(0, "EOF")));
        let lines = c.iter().filter(|e| **e == (0, "LINE")).count();
        assert_eq!(
            lines,
            b.outline().unwrap().len(),
            "one LINE per outline edge"
        );
        let circles = c.iter().filter(|e| **e == (0, "CIRCLE")).count();
        let expected = holes(b, &p.library, true).hits() + holes(b, &p.library, false).hits();
        assert_eq!(circles, expected);
        assert!(circles > 0, "the blinker has through-hole parts");
        assert!(dxf.contains(OUTLINE_LAYER) && dxf.contains(DRILL_LAYER));
    }

    #[test]
    fn outline_loop_is_closed() {
        let p = blinker();
        let dxf = board_dxf(&p.boards[0].pcb, &p.library).unwrap();
        let c = codes(&dxf);
        // Each LINE is 8 pairs: type, layer, x1, y1, z1, x2, y2, z2.
        let starts: Vec<usize> = c
            .iter()
            .enumerate()
            .filter(|(_, e)| **e == (0, "LINE"))
            .map(|(i, _)| i)
            .collect();
        let end_of = |i: usize| (c[i + 5].1, c[i + 6].1);
        let start_of = |i: usize| (c[i + 2].1, c[i + 3].1);
        for w in starts.windows(2) {
            assert_eq!(end_of(w[0]), start_of(w[1]), "edges chain end to start");
        }
        assert_eq!(end_of(*starts.last().unwrap()), start_of(starts[0]));
    }

    #[test]
    fn board_without_outline_gives_none() {
        let p = blinker();
        let mut pcb = p.boards[0].pcb.clone();
        pcb.graphics
            .retain(|g| g.layer != easypro_core::layer::Layer::Outline);
        assert!(board_dxf(&pcb, &p.library).is_none());
    }
}
