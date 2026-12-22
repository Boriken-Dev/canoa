//! The `[store]` table as every layer of canoa.cfg says it (the installed copy beside the program, the system's file, the person's
//! own), and where each catalog entry of it comes from. A change is written to the person's own layer only; what the other layers
//! give is read, never written.

use serde_json::{Map, Value};

use super::catalogs::{same_label, table_of};

/// A table of canoa.cfg as the files hold it: the person's own writing, carried as it is.
pub(crate) type Table = Value;

/// One layer of the configuration's `[store]` table, as the rows of the Store are told where an entry comes from.
#[derive(Clone, Debug)]
pub(crate) struct StoreLayer {
    /// What the person is told the layer is ("the installed canoa.cfg", "your canoa.cfg").
    pub(crate) label: String,
    /// Whether it is the person's own, the one layer a write reaches.
    pub(crate) own: bool,
    /// The folder of the file that holds the layer, where its relative paths are taken from; none when it is not told.
    pub(crate) base: Option<std::path::PathBuf>,
    /// The layer's `[store]` table, or null when it has none.
    pub(crate) table: Table,
}

/// The `[store]` table every layer says together, lowest layer first. A table is merged key by key and a higher layer's value of
/// any other key wins; a catalog is the one thing that is replaced whole, by its label (whatever its case): a higher layer's entry
/// or its `false` takes the place of a lower layer's, and a label only the lower layer names stays.
pub(crate) fn layered(layers: &[&Table]) -> Table {
    let mut out = Table::Null;
    for layer in layers {
        if layer.is_object() {
            put_over(&mut out, layer, 0);
        }
    }
    out
}

/// Puts `from` over `into`; `depth` is 1 for a Store type's table, whose `catalogs` key is merged by label.
fn put_over(into: &mut Table, from: &Table, depth: usize) {
    let Value::Object(from) = from else {
        *into = from.clone();
        return;
    };
    if !into.is_object() {
        *into = Value::Object(Map::new());
    }
    let Some(into) = into.as_object_mut() else {
        return;
    };
    for (key, value) in from {
        if depth == 1 && key == "catalogs" {
            let mut kept: Vec<(String, Table)> = match into.remove(key) {
                Some(Value::Object(held)) => held.into_iter().collect(),
                _ => Vec::new(),
            };
            let Value::Object(labels) = value else {
                into.insert(key.clone(), value.clone());
                continue;
            };
            for (label, entry) in labels {
                match kept.iter().position(|(had, _)| same_label(had, label)) {
                    Some(at) => kept[at] = (label.clone(), entry.clone()),
                    None => kept.push((label.clone(), entry.clone())),
                }
            }
            into.insert(key.clone(), Value::Object(kept.into_iter().collect()));
        } else if value.is_object() {
            put_over(
                into.entry(key.clone()).or_insert(Value::Null),
                value,
                depth + 1,
            );
        } else {
            into.insert(key.clone(), value.clone());
        }
    }
}

/// Says on each of `type`'s `rows` where its entry comes from when a layer other than the person's own gives it: `layer` is that
/// layer's label, and `inherited` is true when the person's own layer does not give the entry, or only turns it off, so what the
/// person can do with it is turn it off or on again, and not take it out. An entry the person's layer replaces is `replaced`.
pub(crate) fn annotate(rows: &mut [Table], kind: &str, layers: &[StoreLayer]) {
    for row in rows {
        let named = &row["label"];
        let Some(label) = named.as_str().map(str::to_owned) else {
            continue;
        };
        let holding: Vec<(&StoreLayer, &Table)> = layers
            .iter()
            .filter_map(|layer| {
                table_of(&layer.table, kind)
                    .as_object()?
                    .iter()
                    .find(|(each, _)| same_label(each, &label))
                    .map(|(_, value)| (layer, value))
            })
            .collect();
        let Some((top, value)) = holding.last() else {
            continue;
        };
        let Some((below, _)) = holding.iter().rev().find(|(layer, _)| !layer.own) else {
            continue;
        };
        if top.own {
            row["layer"] = Value::String(below.label.clone());
            if matches!(**value, Value::Bool(false)) {
                row["inherited"] = Value::Bool(true);
            } else {
                row["origin"] = Value::String("replaced".to_owned());
            }
        } else {
            row["layer"] = Value::String(top.label.clone());
            row["inherited"] = Value::Bool(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::catalogs::{built_in_types, rows_of};
    use super::*;

    #[test]
    fn layers_merge_by_label_a_higher_one_replacing_whole_and_a_lower_one_staying_when_nothing_names_it()
     {
        let installed = json!({"skills": {"catalogs": {"team": {"generator": "lister", "source": "a"}, "Shared": "owner/low"}, "other": 1}});
        let own = json!({"skills": {"catalogs": {"shared": "owner/own", "team": "b"}}, "mcps": {"catalogs": {"x": false}}});
        let table = layered(&[&installed, &Value::Null, &own]);
        let skills = table_of(&table, "skills").as_object().expect("table");
        assert_eq!(
            skills["team"],
            json!("b"),
            "replaced whole, the generator with it"
        );
        assert_eq!(skills["shared"], json!("owner/own"));
        assert!(
            !skills.contains_key("Shared"),
            "a label is the same label in any case"
        );
        assert_eq!(
            table["skills"]["other"], 1,
            "a key that is no catalog is kept"
        );
        assert_eq!(table_of(&table, "mcps")["x"], json!(false));
        assert_eq!(layered(&[&Value::Null]), Value::Null);
    }

    #[test]
    fn a_false_over_a_lower_entry_is_listed_off_and_says_it_is_inherited() {
        let kinds = built_in_types();
        let skills = kinds
            .iter()
            .find(|kind| kind.id == "skills")
            .expect("skills");
        let layer = |own: bool, table: Table| StoreLayer {
            label: if own { "yours" } else { "installed" }.to_owned(),
            own,
            base: None,
            table,
        };
        let layers = [
            layer(
                false,
                json!({"skills": {"catalogs": {"team": "owner/team", "kept": "owner/kept"}}}),
            ),
            layer(
                true,
                json!({"skills": {"catalogs": {"team": false, "kept": "owner/mine"}}}),
            ),
        ];
        let table = layered(&layers.iter().map(|layer| &layer.table).collect::<Vec<_>>());
        let mut rows = rows_of(skills, table_of(&table, "skills"));
        annotate(&mut rows, "skills", &layers);
        let row = |label: &str| {
            rows.iter()
                .find(|row| row["label"] == label)
                .expect("row")
                .clone()
        };
        assert_eq!(row("team")["enabled"], false);
        assert_eq!(row("team")["inherited"], true);
        assert_eq!(row("team")["layer"], "installed");
        assert_eq!(row("kept")["origin"], "replaced");
        assert!(row("kept").get("inherited").is_none());
        assert!(
            row("anthropics").get("layer").is_none(),
            "a default is no layer's"
        );
    }
}
