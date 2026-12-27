// Compile-verified copy of the CONTRACT.md example.
fn main() {
    use flux_ast::{BoundNode, ConstraintNode, Severity, SignalRef, Value};
    let leaf = ConstraintNode::Bound(BoundNode {
        signal: SignalRef::local("temp"),
        lower: Value::Float(0.0),
        upper: Value::Float(80.0),
        severity: Severity::Hard,
    });
    let tree = ConstraintNode::And(vec![leaf.clone(), ConstraintNode::Not(Box::new(leaf))]);
    assert_eq!(tree.leaf_count(), 2);
    assert_eq!(tree.max_severity(), Severity::Hard);
    assert!(!tree.is_distributed());
}
