//! Static report drawing using persisted FBD positions and the editor's pin layout.
use super::escape;
use crate::{
    fbd::{Block, BlockKind},
    networks::Network,
};
fn output_y(block: &Block, pin: usize) -> f32 {
    block.y
        + 48.
        + if block.kind == BlockKind::UserFb {
            pin as f32 * 24.
        } else {
            (block.height() - 120.) / 2.
        }
}
fn text(svg: &mut String, x: f32, y: f32, value: &str, anchor: &str, limit: usize) {
    let short: String = value.chars().take(limit).collect();
    let short = if value.chars().count() > limit {
        format!("{short}…")
    } else {
        short
    };
    svg.push_str(&format!("<text x=\"{x}\" y=\"{y}\" text-anchor=\"{anchor}\" stroke=\"none\" fill=\"currentColor\"><title>{}</title>{}</text>",escape(value),escape(&short)));
}
pub(super) fn render(network: &Network) -> String {
    let graph = &network.graph;
    let width = graph
        .blocks
        .iter()
        .map(|block| block.x + 180.)
        .fold(300., f32::max)
        + 80.;
    let bottom = graph
        .blocks
        .iter()
        .map(|block| block.y + block.height())
        .fold(100., f32::max);
    let routed = graph
        .wires
        .iter()
        .filter(|wire| {
            let source = graph.blocks.iter().find(|block| block.id == wire.from);
            let target = graph.blocks.iter().find(|block| block.id == wire.to);
            wire.feedback
                || source
                    .zip(target)
                    .is_some_and(|(from, to)| to.x <= from.x + 180.)
        })
        .count();
    let height = bottom + 100. + routed as f32 * 18.;
    let color = if network.enabled {
        "#173f55"
    } else {
        "#777777"
    };
    let fill = if network.enabled {
        "#ffffff"
    } else {
        "#f3f3f3"
    };
    let mut svg=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-40 -40 {width} {height}\" role=\"img\" aria-label=\"Configured FBD network\" style=\"width:100%;height:auto;color:{color}\"><title>{}</title><rect x=\"-40\" y=\"-40\" width=\"{width}\" height=\"{height}\" fill=\"{fill}\"/><g stroke=\"currentColor\" stroke-width=\"1.5\" font-family=\"sans-serif\" font-size=\"11\">",escape(&network.name));
    let mut lane = 0;
    for wire in &graph.wires {
        let Some(from) = graph.blocks.iter().find(|block| block.id == wire.from) else {
            continue;
        };
        let Some(to) = graph.blocks.iter().find(|block| block.id == wire.to) else {
            continue;
        };
        let x1 = from.x + 180.;
        let y1 = output_y(from, wire.from_pin);
        let x2 = to.x;
        let y2 = to.y + 48. + wire.pin as f32 * 24.;
        let points = if wire.feedback || x2 <= x1 {
            lane += 1;
            let y = bottom + 30. + lane as f32 * 18.;
            format!(
                "{x1},{y1} {},{y1} {},{y} {},{y} {},{y2} {x2},{y2}",
                x1 + 18.,
                x1 + 18.,
                x2 - 18.,
                x2 - 18.
            )
        } else {
            let mid = (x1 + x2) / 2.;
            format!("{x1},{y1} {mid},{y1} {mid},{y2} {x2},{y2}")
        };
        svg.push_str(&format!("<polyline data-from=\"{}\" data-from-pin=\"{}\" data-to=\"{}\" data-to-pin=\"{}\" points=\"{points}\" fill=\"none\"{}><title>{}</title></polyline>",wire.from,wire.from_pin,wire.to,wire.pin,if wire.feedback {" stroke-dasharray=\"6 4\""} else {""},escape(&format!("{}:{} → {}:{} · previous-scan: {} · inverted: {}",wire.from,wire.from_pin,wire.to,wire.pin,wire.feedback,wire.inverted))));
        if wire.inverted {
            svg.push_str(&format!(
                "<circle data-inverted=\"true\" cx=\"{}\" cy=\"{y2}\" r=\"5\" fill=\"{fill}\"/>",
                x2 - 6.
            ));
        }
    }
    for block in &graph.blocks {
        svg.push_str(&format!("<g data-block=\"{}\"><rect x=\"{}\" y=\"{}\" width=\"180\" height=\"{}\" rx=\"3\" fill=\"{fill}\"/>",block.id,block.x,block.y,block.height()));
        text(
            &mut svg,
            block.x + 90.,
            block.y + 22.,
            &format!("{} · {}", block.id, block.label()),
            "middle",
            24,
        );
        text(
            &mut svg,
            block.x + 90.,
            block.y + block.height() - 12.,
            &block.name,
            "middle",
            24,
        );
        for pin in 0..block.inputs() {
            let y = block.y + 48. + pin as f32 * 24.;
            svg.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{y}\" r=\"3\" fill=\"{fill}\"/>",
                block.x
            ));
            text(
                &mut svg,
                block.x + 8.,
                y + 4.,
                &block.input_name(pin),
                "start",
                12,
            );
        }
        for pin in 0..block.outputs() {
            let y = output_y(block, pin);
            svg.push_str(&format!(
                "<circle cx=\"{}\" cy=\"{y}\" r=\"3\" fill=\"{fill}\"/>",
                block.x + 180.
            ));
            text(
                &mut svg,
                block.x + 172.,
                y + 4.,
                &block.output_name_at(pin),
                "end",
                12,
            );
        }
        svg.push_str("</g>");
    }
    svg.push_str("</g></svg>");
    svg
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn svg_preserves_block_positions_connections_and_marks_inversion_and_feedback() {
        let mut network = crate::networks::Document::demo().networks.remove(0);
        network.graph.wires[0].inverted = true;
        network.graph.wires[0].feedback = true;
        network.graph.blocks[0].name = "<script> & æøå".into();
        let svg = render(&network);
        assert!(svg.contains("data-block=\"1\""));
        assert!(svg.contains("x=\"40\" y=\"70\""));
        assert!(svg.contains("data-from=\"1\" data-from-pin=\"0\" data-to=\"2\" data-to-pin=\"0\""));
        assert!(svg.contains("stroke-dasharray=\"6 4\""));
        assert!(svg.contains("data-inverted=\"true\""));
        assert!(!svg.contains("<script>"));
        assert!(svg.contains("&lt;script&gt; &amp; æøå"));
        network.enabled = false;
        assert!(render(&network).contains("#777777"));
    }
    #[test]
    fn an_empty_network_has_finite_positive_bounds() {
        let mut network = crate::networks::Document::default().networks.remove(0);
        network.graph.blocks.clear();
        network.graph.wires.clear();
        let svg = render(&network);
        assert!(svg.contains("viewBox=\"-40 -40 380 200\""));
        assert!(!svg.contains("NaN"));
    }
}
