//! スキーマの中を歩く関数。`$ref` の列挙と、値を進めない `$ref` の輪の検出。

use std::collections::HashSet;

use jsonschema::{Registry, uri};
use semantic_agent_schema_domain::{ErrorCode, Failure};
use serde_json::Value;

/// 値でなくスキーマの外のデータを持つキーワード。この中は歩かない。
const DATA_KEYWORDS: [&str; 5] = ["x-prompt", "enum", "const", "default", "examples"];

/// 子の名前を key に持つキーワード。この直下の key はキーワードでなく名前である。
const NAME_MAPS: [&str; 4] = [
    "properties",
    "$defs",
    "patternProperties",
    "dependentSchemas",
];

/// 同じ値に重ねて当たる子のキーワード（配列）。
const SAME_VALUE_LISTS: [&str; 3] = ["allOf", "anyOf", "oneOf"];

/// 同じ値に重ねて当たる子のキーワード（1 つ）。
const SAME_VALUE_SINGLES: [&str; 4] = ["not", "if", "then", "else"];

/// `node` の中の、スキーマになりうるオブジェクトすべて（`node` 自身を含む）。
pub(crate) fn schema_nodes(node: &Value) -> Vec<&Value> {
    let mut found = Vec::new();
    collect_nodes(node, &mut found);
    found
}

fn collect_nodes<'a>(node: &'a Value, found: &mut Vec<&'a Value>) {
    match node {
        Value::Object(map) => {
            found.push(node);
            for (key, child) in map {
                if DATA_KEYWORDS.contains(&key.as_str()) {
                    continue;
                }
                if NAME_MAPS.contains(&key.as_str()) {
                    if let Value::Object(named) = child {
                        for value in named.values() {
                            collect_nodes(value, found);
                        }
                    }
                } else {
                    collect_nodes(child, found);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_nodes(item, found);
            }
        }
        _ => {}
    }
}

/// スキーマになりうるオブジェクトの `$ref`（文字列のものだけ）。
pub(crate) fn reference_of(node: &Value) -> Option<&str> {
    node.get("$ref").and_then(Value::as_str)
}

/// `$ref` の `#` より前。空なら同じ resource を指す。
pub(crate) fn resource_part(reference: &str) -> &str {
    reference.split('#').next().unwrap_or("")
}

fn unresolvable(resource: &str, reference: &str, reason: &str) -> Failure {
    Failure::new(
        ErrorCode::SchemaViolation,
        resource,
        format!("{resource} の $ref {reference:?} を解けない（{reason}）"),
        "$ref の先のスキーマを --schemas のディレクトリに置くか、$ref を直す",
    )
}

/// 値を進めずに `$ref` を輪にたどれるスキーマの組を探す。見つけたら `schema_violation` の Failure を返す。
/// 値を進める所（properties ・ items など）を通る再帰は、輪とみなさない。
pub(crate) fn reject_reference_cycles(
    registry: &Registry<'static>,
    schema_id: &str,
) -> Result<(), Failure> {
    let base = uri::from_str(schema_id).map_err(|error| {
        Failure::new(
            ErrorCode::SchemaViolation,
            schema_id,
            format!("{schema_id} は URI の形でない（{error}）"),
            "$id を URI にする",
        )
    })?;
    let root = registry
        .resolver(base)
        .lookup(schema_id)
        .map_err(|error| unresolvable(schema_id, schema_id, &error.to_string()))?;
    let mut walk = CycleWalk {
        registry,
        done: HashSet::new(),
        stack: Vec::new(),
    };
    for node in schema_nodes(root.contents()) {
        walk.follow(schema_id, node)?;
    }
    Ok(())
}

struct CycleWalk<'r> {
    registry: &'r Registry<'static>,
    done: HashSet<usize>,
    stack: Vec<usize>,
}

impl<'r> CycleWalk<'r> {
    fn follow(&mut self, resource: &str, node: &'r Value) -> Result<(), Failure> {
        let key = std::ptr::from_ref(node) as usize;
        if self.stack.contains(&key) {
            return Err(Failure::new(
                ErrorCode::SchemaViolation,
                resource,
                format!("{resource} の $ref が、値を進めないまま輪になっている"),
                "輪の途中の $ref を、properties や items の中に移すか、取り除く",
            ));
        }
        if !self.done.insert(key) {
            return Ok(());
        }
        self.stack.push(key);
        let result = self.follow_children(resource, node);
        self.stack.pop();
        result
    }

    fn follow_children(&mut self, resource: &str, node: &'r Value) -> Result<(), Failure> {
        if let Some(reference) = reference_of(node) {
            let base = uri::from_str(resource)
                .map_err(|error| unresolvable(resource, reference, &error.to_string()))?;
            let resolved = self
                .registry
                .resolver(base)
                .lookup(reference)
                .map_err(|error| unresolvable(resource, reference, &error.to_string()))?;
            let target = match resource_part(reference) {
                "" => resource.to_owned(),
                other => other.to_owned(),
            };
            self.follow(&target, resolved.contents())?;
        }
        for keyword in SAME_VALUE_LISTS {
            if let Some(Value::Array(items)) = node.get(keyword) {
                for item in items {
                    self.follow(resource, item)?;
                }
            }
        }
        for keyword in SAME_VALUE_SINGLES {
            if let Some(child) = node.get(keyword) {
                self.follow(resource, child)?;
            }
        }
        if let Some(Value::Object(named)) = node.get("dependentSchemas") {
            for child in named.values() {
                self.follow(resource, child)?;
            }
        }
        Ok(())
    }
}
