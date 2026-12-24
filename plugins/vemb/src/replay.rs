//! A file is a start (`genesis`) and a list of edits (`log`), of which the first `cursor` count: the rest was undone.
//! Playing them back gives the design as it is now.

use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
pub struct Design {
    pub title: Option<String>,
    pub fabric: Option<String>,
    /// Shapes and blocks of stitches, in sewing order.
    pub items: Vec<Map<String, Value>>,
    /// Folder: its name and the folder it is in.
    folders: HashMap<String, (String, Option<String>)>,
    /// Object: the folder it is in.
    places: HashMap<String, String>,
    pub palette: Vec<Map<String, Value>>,
    /// Color of the palette: the real thread.
    pub threads: HashMap<String, Value>,
    /// "one|next": connected, jump or trim.
    pub links: HashMap<String, String>,
    /// Edits this plugin doesn't know, and how often they come.
    pub unknown: BTreeMap<String, u32>,
}

fn word(v: &Value) -> Option<String> {
    v.as_str().map(Into::into)
}
fn words(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(word).collect()
}
fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn maps(v: &Value) -> impl Iterator<Item = Map<String, Value>> + '_ {
    list(v).filter_map(|o| o.as_object().cloned())
}
fn has(m: &Map<String, Value>, key: &str, v: &str) -> bool {
    m.get(key).and_then(Value::as_str) == Some(v)
}

impl Design {
    pub fn new(root: &Value) -> Result<Design, String> {
        let start = &root["genesis"];
        let log = root["log"].as_array().ok_or("this file has no list of edits")?;
        let mut d = Design { title: word(&start["title"]), fabric: word(&start["fabricPresetId"]), ..Default::default() };
        d.palette.extend(maps(&start["palette"]));
        d.items.extend(maps(&start["blocks"]).chain(maps(&start["vectorObjects"])));
        let order: HashMap<String, usize> = words(&start["stitchOrder"]).into_iter().enumerate().map(|(i, id)| (id, i)).collect();
        d.items.sort_by_key(|o| o.get("id").and_then(Value::as_str).and_then(|id| order.get(id)).copied().unwrap_or(usize::MAX));
        for (id, f) in start["sceneTree"]["folders"].as_object().into_iter().flatten() {
            d.folders.insert(id.clone(), (word(&f["name"]).unwrap_or_default(), None));
        }
        for pair in list(&start["sceneTree"]["children"]) {
            d.put(&words(&pair[1]), word(&pair[0]).filter(|p| !p.is_empty()));
        }
        let cursor = root["cursor"].as_u64().map_or(log.len(), |c| c as usize);
        for e in log.iter().take(cursor) {
            let kind = e["type"].as_str().unwrap_or("without a name");
            if d.play(kind, &e["payload"]).is_none() {
                *d.unknown.entry(kind.into()).or_default() += 1;
            }
        }
        Ok(d)
    }

    fn find(&mut self, id: &Value) -> Option<&mut Map<String, Value>> {
        let id = id.as_str()?;
        self.items.iter_mut().find(|o| has(o, "id", id))
    }

    fn put(&mut self, ids: &[String], folder: Option<String>) {
        for id in ids {
            if let Some(f) = self.folders.get_mut(id) {
                f.1 = folder.clone();
            } else if let Some(f) = &folder {
                self.places.insert(id.clone(), f.clone());
            } else {
                self.places.remove(id);
            }
        }
    }

    /// The name of the innermost group.
    pub fn group(&self, id: &str) -> Option<String> {
        self.folders.get(self.places.get(id)?).map(|f| f.0.clone()).filter(|n| !n.is_empty())
    }

    /// None: not understood, or about something that isn't there.
    fn play(&mut self, kind: &str, p: &Value) -> Option<()> {
        match kind {
            "design.set_title" => self.title = word(&p["title"]),
            "design.set_fabric_preset" => self.fabric = word(&p["fabricPresetId"]),
            "vector.add" | "block.add" => self.items.push(p.as_object()?.clone()),
            "import.svg" => {
                self.items.extend(maps(&p["objects"]));
                self.palette.extend(maps(&p["newPaletteColors"]));
            }
            "vector.update_shape" | "vector.update_transform" | "block.update_transform" => {
                let new = p.as_object()?;
                let o = self.find(&p["id"])?;
                o.extend(new.iter().filter(|(k, _)| matches!(k.as_str(), "shape" | "transform" | "fillParams")).map(|(k, v)| (k.clone(), v.clone())));
            }
            "vector.update_fill_params" => {
                let new = p["params"].as_object()?;
                let set = self.find(&p["id"])?.entry("fillParams").or_insert_with(|| Map::new().into()).as_object_mut()?;
                set.extend(new.iter().map(|(k, v)| (k.clone(), v.clone())));
            }
            "vector.boolean_op" => {
                let (ids, made) = (words(&p["ids"]), words(&p["resultIds"]));
                let at = self.items.iter().position(|o| ids.iter().any(|i| has(o, "id", i)))?;
                let old = self.items[at].clone();
                self.items.retain(|o| !ids.iter().any(|i| has(o, "id", i)));
                let new = made.into_iter().enumerate().map(|(i, id)| {
                    let mut o = old.clone();
                    o.insert("id".into(), id.into());
                    for (key, from) in [("shape", "resultPaths"), ("color", "resultColors"), ("color_name", "resultColorNames"), ("fillParams", "resultFillParamsArray")] {
                        o.insert(key.into(), p[from][i].clone());
                    }
                    o.remove("transform"); // the result is where it is drawn
                    o.remove("customName");
                    o
                });
                self.items.splice(at..at, new.collect::<Vec<_>>());
            }
            "vector.delete" | "block.delete" => {
                let ids = words(&p["ids"]);
                self.items.retain(|o| !ids.iter().any(|i| has(o, "id", i)));
            }
            "object.set_color" => {
                let o = self.find(&p["id"])?;
                o.insert("color".into(), p["color"].clone());
                o.insert("color_name".into(), p["colorName"].clone());
            }
            "object.set_visibility" => {
                self.find(&p["id"])?.insert("visible".into(), p["visible"].clone());
            }
            "object.rename" => {
                self.find(&p["id"])?.insert("customName".into(), p["customName"].clone());
            }
            "vector.set_requires_entitlement" => {
                self.find(&p["id"])?.insert("requiresEntitlement".into(), p["requiresEntitlement"].clone());
            }
            "palette.add" => self.palette.push(p["color"].as_object()?.clone()),
            "palette.remove" => {
                let id = p["colorId"].as_str()?;
                self.palette.retain(|c| !has(c, "id", id));
            }
            "palette.rename" | "palette.update_color" => {
                let id = p["colorId"].as_str()?;
                let color = self.palette.iter_mut().find(|c| has(c, "id", id))?;
                if kind == "palette.rename" {
                    color.insert("name".into(), p["name"].clone());
                } else {
                    color.insert("hex".into(), p["newHex"].clone());
                    let old = p["oldHex"].as_str()?.to_lowercase();
                    for o in &mut self.items {
                        if o.get("color").and_then(Value::as_str).is_some_and(|c| c.to_lowercase() == old) {
                            o.insert("color".into(), p["newHex"].clone());
                        }
                    }
                }
            }
            "thread.set_catalog_mapping" => {
                self.threads.insert(word(&p["paletteColorId"])?, p["mapping"].clone());
            }
            "scene.create" => {
                self.folders.insert(word(&p["id"])?, (word(&p["name"]).unwrap_or_default(), word(&p["parentId"])));
            }
            "scene.rename" => self.folders.get_mut(p["id"].as_str()?)?.0 = word(&p["name"])?,
            "scene.reparent" => self.put(&words(&p["ids"]), word(&p["newParentId"])),
            "scene.delete" => {
                let id = p["id"].as_str()?;
                let parent = self.folders.remove(id)?.1;
                let inside = |(k, v): (&String, &String)| (v == id).then(|| k.clone());
                let mut ids: Vec<String> = self.places.iter().filter_map(inside).collect();
                ids.extend(self.folders.iter().filter(|(_, f)| f.1.as_deref() == Some(id)).map(|(k, _)| k.clone()));
                self.put(&ids, parent);
            }
            "stitch.reorder_many" => {
                let ids = words(&p["ids"]);
                let (moved, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.items).into_iter().partition(|o| ids.iter().any(|i| has(o, "id", i)));
                self.items = rest;
                let at = p["beforeId"].as_str().and_then(|b| self.items.iter().position(|o| has(o, "id", b))).unwrap_or(self.items.len());
                self.items.splice(at..at, moved);
            }
            "connection.set_override" => {
                self.links.insert(word(&p["key"])?, word(&p["type"])?);
            }
            "connection.clear_override" => {
                self.links.remove(p["key"].as_str()?);
            }
            // Nothing that is sewn.
            "palette.reorder" | "palette.set_current_color" | "object.set_locked" => {}
            k if k.starts_with("guide.") || k.starts_with("reference") => {}
            _ => return None,
        }
        Some(())
    }
}
