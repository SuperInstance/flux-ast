# flux-ast

A typed syntax tree for constraints — bounds, deltas, relations,
confidence and class-membership leaves under logical combinators, with
severity and multi-agent delegation nodes — plus three whole-tree queries:
leaf count, maximum severity, and distributedness. It is a data
definition, not an evaluator or a code generator.

## Why it exists

When the same constraint is written in several representations (a DSL,
bytecode, a formal model, a hardware description), the copies drift:
`vel ≤ 300` in one, `vel < 301` in another, an 8-bit operand silently
overflowing a bound of 150 in a third. A single typed tree that every
representation is generated from removes the drift by construction.

Negative space, stated plainly: **this crate contains no generators, no
evaluator, no validator, and no serialisation.** Earlier wording claimed
downstream representations "are GENERATED from this AST"; no such code is
in this crate. What ships is the tree type and the three queries below, so
that generators elsewhere can share one definition. If you need constraint
*solving* or *checking* against live values, you need a solver/checker
crate, not this one. If you need a wire format, you must define one; the
types derive `Debug, Clone, PartialEq` (and `Eq, Hash` where floats allow)
but not `serde` traits.

## Theory

A `ConstraintNode` is a tree. Leaves (primitive constraints):

| Node | Intended reading | Severity field |
|------|------------------|----------------|
| `Bound(BoundNode)` | `lower ≤ signal ≤ upper` | yes |
| `Delta(DeltaNode)` | `|signal[t] − signal[t−w]| ≤ max_delta` over a `Window` (`PerFrame`, `Sliding(n)`, `Cumulative`) | yes |
| `Relation(RelationNode)` | `relation(signal_a, signal_b)`: `MutuallyExclusive`, `IncreasesWith`, `DecreasesWith`, `Proportional(f64)` | yes |
| `Confidence(ConfidenceNode)` | `signal.confidence ≥ threshold` (`f64`) | yes |
| `Semantic(SemanticNode)` | `signal.class ∈ allowed_classes`, optional `u64` mask | yes |

Meta-nodes: `Delegate(DelegateNode)` (a boxed constraint handed from
`source_agent` to `target_agent` under `Sync`/`Async`/`CoIterate`) and
`CoIterate(CoIterateNode)` (agents, a list of constraints, a
`ConvergenceCriteria`, a `ResolutionPolicy`). Combinators: `And(Vec)`,
`Or(Vec)`, `Not(Box)`, `Implies(Box, Box)`. A `SignalRef` is a name with
optional tensor index and optional owning agent; its `Display` is
`name`, `name[i]`, `agent.name`, or `agent.name[i]`. A `Value` is
`Integer(i64)`, `Float(f64)`, `Bool(bool)`, or `Symbol(String)`.
`Severity` is `Hard` (never relax), `Soft` (may weaken under conflict),
or `Default` (relax first) — a labelling convention for downstream
tools; nothing in this crate enforces or relaxes anything.

**Query semantics (exact, including the sharp edges).** These are pinned
by tests; a reader who assumes the obvious recursion will be wrong twice.

- `leaf_count()`: `And`/`Or` sum their children, `Not`/`Implies` recurse,
  each primitive leaf counts 1, a `Delegate` counts **1** (its inner
  constraint is not counted), and a `CoIterate` counts **0** regardless of
  how many constraints it holds. `And(vec![])` counts 0.
- `max_severity()`: the maximum over primitive leaves under
  `Hard > Soft > Default`; `Delegate` and `CoIterate` contribute
  `Default` **even if their inner constraints are `Hard`**, and an empty
  `And`/`Or` is `Default`.
- `is_distributed()`: true iff the tree contains a `Delegate` or
  `CoIterate`, or a `Relation` whose either signal has an owning agent.
  A `Bound` on a remote signal (`SignalRef::remote`) does **not** make
  the tree distributed.
- `has_temporal()`: true iff the tree contains a `Delegate` with
  `Async` or `CoIterate` protocol. The temporal types
  (`TemporalBoundNode`, `TemporalDelegateNode`, `DriftMonitorNode`,
  `Checkpoint`, `TemporalFault`) are standalone structs, **not**
  `ConstraintNode` variants, so no tree can contain them and
  `has_temporal` never sees them.

All queries are O(number of nodes) and recurse to tree depth.

## Worked example

```rust
use flux_ast::*;

let constraint = ConstraintNode::And(vec![
    ConstraintNode::Bound(BoundNode {
        signal: SignalRef::local("velocity"),
        lower: Value::Integer(0),
        upper: Value::Integer(300),
        severity: Severity::Hard,
    }),
    ConstraintNode::Delta(DeltaNode {
        signal: SignalRef::local("velocity"),
        max_delta: Value::Integer(15),
        window: Window::PerFrame,
        severity: Severity::Hard,
    }),
]);
assert_eq!(constraint.leaf_count(), 2);
assert_eq!(constraint.max_severity(), Severity::Hard);
assert!(!constraint.is_distributed());

// The sharp edges, asserted so they cannot drift silently:
let delegated = ConstraintNode::Delegate(DelegateNode {
    source_agent: "forgemaster".to_string(),
    target_agent: "oracle1".to_string(),
    constraint: Box::new(constraint.clone()),
    protocol: DelegateProtocol::Sync,
});
assert_eq!(delegated.leaf_count(), 1); // inner leaves not counted
assert_eq!(delegated.max_severity(), Severity::Default); // inner Hard invisible
assert!(delegated.is_distributed());
assert!(!delegated.has_temporal()); // Sync; Async would be true
```

## API guide

Install:

```toml
[dependencies]
flux-ast = "0.1.2"
```

Types: `SignalRef` (`local`/`indexed`/`remote` constructors), `Value`,
`Severity`, `Window`, `Relation`, `DelegateProtocol`,
`ConvergenceCriteria` (`MaxIterations(usize)`, `Tolerance(f64)`,
`TimeoutMs(u64)`), `ResolutionPolicy` (`Priority`, `Voting`,
`Arbiter(String)`), the seven node structs, `ConstraintNode`, and the
standalone temporal structs named above. Methods are exactly the four
queries: `leaf_count() -> usize`, `max_severity() -> Severity`,
`is_distributed() -> bool`, `has_temporal() -> bool`. There are no
constructors or builders for nodes; struct literals are the API, so all
fields are public.

Failure modes: no function returns `Result`/`Option` and none panics on
its own. The failure mode is structural: a deeply nested tree (built by
hand or deserialised by your own code) recurses in every query and in
`Drop`, so depth is bounded by stack. `Value::Float(f64::NAN)` makes
`PartialEq` reflexive-false, as usual for floats. Nothing validates that
`lower ≤ upper`, that a confidence threshold lies in `[0, 1]`, or that a
semantic mask matches `allowed_classes` — invalid trees are
representable and queryable.

## Limitations

- No evaluation against signal values, no generation to any downstream
  representation, no parsing, no serialisation, no validation.
- `leaf_count`/`max_severity` do not see inside `Delegate`/`CoIterate`;
  severity-based triage over delegated constraints must recurse manually.
- Temporal node types are disconnected from `ConstraintNode`.
- Zero dependencies; edition 2021; no `no_std` support (`String`/`Vec`
  throughout).

## Not this? Look next

- Need constraints *checked* at runtime (range checks, precision classes)?
  See [flux-lucid](https://crates.io/crates/flux-lucid) — intent vectors
  and batch range checks; it does not consume this AST.
- Need the FLUX instruction set / VM rather than a constraint tree? See
  the `flux-isa` / `flux-vm` line on crates.io; this crate defines no
  opcodes and executes nothing.
- Need a general-purpose expression AST with evaluation? Use a parser/
  evaluator crate for your language; this tree's leaves are constraint
  shapes, not arithmetic.

## Goes with

Recipe: your front end builds a `ConstraintNode` tree → triage with
`max_severity()`/`leaf_count()` (recursing into delegates yourself) →
your generator/evaluator (not in this crate) walks the public fields.
The shared format is the Rust type itself; there is no wire format, so
cross-process handoff needs your own serialisation layer.

## Help improve / expand

- Make `leaf_count`/`max_severity` recurse into `Delegate` and
  `CoIterate`, or rename them to say they do not; pin the chosen semantics
  with the doctest above updated in the same commit. Done when
  `cargo test` passes and the README table matches.
- Add `TemporalBound`/`DriftMonitor` as `ConstraintNode` variants and
  extend `has_temporal`, or delete the standalone temporal structs.
- Add optional `serde` derives behind a feature; pin a round-trip test
  for a tree containing every variant.

## References

- The drift problem this design answers is the classic single-source-of-
  truth argument for generated artefacts; see e.g. the model-driven
  engineering literature. No external text defines these node types;
  the definitions above are the crate's own and are verified against
  `src/lib.rs` as shipped.

## License

MIT (the `LICENSE` file; earlier manifest metadata said
"MIT OR Apache-2.0" and pointed at a different repository — both
corrected in 0.1.2).
