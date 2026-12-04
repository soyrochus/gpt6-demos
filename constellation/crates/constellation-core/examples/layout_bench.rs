use constellation_core::{layout::*, *};
use std::time::Instant;
fn main() {
    for n in [500, 1000] {
        let mut g = Graph::default();
        for i in 0..n {
            g.nodes.push(Node {
                id: format!("n{i:04}"),
                labels: vec![],
                properties: Props::new(),
            })
        }
        for i in 0..4 * n {
            let a = &g.nodes[i % n];
            let b = &g.nodes[(i * 73 + 19 + i / n) % n];
            g.edges.push(Edge {
                id: format!("e{i}"),
                source: a.id.clone(),
                target: b.id.clone(),
                relationship: None,
                directed: true,
                properties: Props::new(),
            });
        }
        let start = Instant::now();
        let positions = layout(
            g,
            Positions::new(),
            Default::default(),
            true,
            300,
            1.,
            &false.into(),
        )
        .unwrap();
        assert_eq!(positions.len(), n);
        println!(
            "{n} nodes, {} edges, 300 spatial iterations: {:.3}s",
            n * 4,
            start.elapsed().as_secs_f64()
        );
    }
}
