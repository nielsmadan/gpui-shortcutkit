#![allow(dead_code)]

use std::collections::BTreeMap;

use serde_json::Value;

#[derive(Debug, Clone)]
pub struct A11yNode {
    pub key: String,
    pub role: String,
    pub label: Option<String>,
    pub description: Option<String>,
    pub keyboard_shortcut: Option<String>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub toggled: Option<String>,
    pub orientation: Option<String>,
    pub level: Option<u64>,
    pub position_in_set: Option<u64>,
    pub size_of_set: Option<u64>,
    pub actions: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct A11yTree {
    pub gpui_focus: Option<String>,
    pub tab_stop_count: u64,
    pub nodes: BTreeMap<String, A11yNode>,
}

impl A11yTree {
    pub fn parse(json: &str) -> Self {
        let root: Value = serde_json::from_str(json).expect("valid debug_a11y_tree_json");
        let gpui_focus = root["gpui_focus"].as_str().map(str::to_string);
        let tab_stop_count = root["frame"]["tab_stop_count"].as_u64().unwrap_or(0);

        let mut nodes = BTreeMap::new();
        if let Some(map) = root["nodes"].as_object() {
            for (key, value) in map {
                let aria = &value["aria"];
                let actions = aria["on_action"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();

                nodes.insert(
                    key.clone(),
                    A11yNode {
                        key: key.clone(),
                        role: aria["role"].as_str().unwrap_or("").to_string(),
                        label: aria["label"].as_str().map(str::to_string),
                        description: aria["description"].as_str().map(str::to_string),
                        keyboard_shortcut: aria["keyboard_shortcut"].as_str().map(str::to_string),
                        selected: aria["selected"].as_bool(),
                        expanded: aria["expanded"].as_bool(),
                        toggled: aria["toggled"].as_str().map(str::to_string),
                        orientation: aria["orientation"].as_str().map(str::to_string),
                        level: aria["level"].as_u64(),
                        position_in_set: aria["position_in_set"].as_u64(),
                        size_of_set: aria["size_of_set"].as_u64(),
                        actions,
                    },
                );
            }
        }

        Self {
            gpui_focus,
            tab_stop_count,
            nodes,
        }
    }

    pub fn focused_node(&self) -> Option<&A11yNode> {
        let key = self.gpui_focus.as_deref()?;
        self.nodes.get(key)
    }

    pub fn nodes_with_role<'a>(&'a self, role: &'a str) -> Vec<&'a A11yNode> {
        self.nodes
            .values()
            .filter(|node| node.role == role)
            .collect()
    }

    pub fn find_by_role_and_label(&self, role: &str, label: &str) -> Option<&A11yNode> {
        self.nodes
            .values()
            .find(|node| node.role == role && node.label.as_deref() == Some(label))
    }
}
