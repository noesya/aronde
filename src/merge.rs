// SPDX-FileCopyrightText: 2026 noesya
// SPDX-License-Identifier: EUPL-1.2

//! Deep merge of JSON values, to complete an existing file (e.g.
//! opencode.json) without losing the current content and without
//! reordering its keys:
//! - objects: recursive merge; an existing key keeps its place;
//! - arrays: new values are appended at the end, without duplicates;
//! - scalars: the existing value wins, a set value is never replaced;
//! - missing keys: appended at the end, in the incoming file's order.

use serde_json::{map::Entry, Map, Value};

pub fn merge(existing: Value, incoming: &Value) -> Value {
    match (existing, incoming) {
        (Value::Object(base), Value::Object(new)) => {
            let mut result: Map<String, Value> = base;
            for (key, value) in new {
                match result.entry(key.clone()) {
                    Entry::Occupied(mut slot) => {
                        let current = slot.get().clone();
                        let merged = match (&current, value) {
                            (Value::Object(_), Value::Object(_)) => merge(current, value),
                            (Value::Array(existing), Value::Array(addition)) => {
                                let mut list = existing.clone();
                                for element in addition {
                                    if !list.contains(element) {
                                        list.push(element.clone());
                                    }
                                }
                                Value::Array(list)
                            }
                            _ => current, // the existing value wins
                        };
                        slot.insert(merged);
                    }
                    Entry::Vacant(slot) => {
                        slot.insert(value.clone());
                    }
                }
            }
            Value::Object(result)
        }
        (existing, _) => existing, // outside an object, the existing value wins
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn order_kept_and_additions_appended() {
        let existing = json!({"a": 1, "b": {"x": true}, "c": [1, 2]});
        let incoming = json!({"c": [2, 3], "d": "new", "b": {"y": false}});
        let merged = merge(existing, &incoming);
        let object = merged.as_object().unwrap();
        assert_eq!(
            object.keys().collect::<Vec<_>>(),
            ["a", "b", "c", "d"]
        );
        assert_eq!(object["a"], json!(1)); // the existing value wins
        assert_eq!(object["b"]["x"], json!(true)); // nested kept
        assert_eq!(object["b"]["y"], json!(false)); // nested added
        assert_eq!(object["c"], json!([1, 2, 3])); // list completed without duplicate
        assert_eq!(object["d"], json!("new"));
    }

    #[test]
    fn existing_always_wins() {
        let existing = json!({"k": "keep-me"});
        let incoming = json!({"k": "replace-me"});
        assert_eq!(merge(existing, &incoming), json!({"k": "keep-me"}));
    }
}
