//! PURGE: removes the block definitions and layers that nothing uses.
//!
//! It runs on the whole drawing at once, as the dialog's Purge All does. Layer 0 and the current
//! layer are kept, and so is any layer that holds an object or an item of a block. Other
//! purgeable kinds (linetypes, text styles, dimension styles, shapes) are not done.

use super::App;
use mcad_db::ObjectKind;
use mcad_db::blocks::BlockItem;

impl App {
    pub(crate) fn purge(&mut self) {
        let Some(doc) = self.document() else {
            return;
        };
        let (current, mut used) = (doc.current_layer.to_ascii_uppercase(), Vec::<String>::new());
        for o in doc.db.objects() {
            if let ObjectKind::Entity { layer, .. } = &o.kind {
                used.push(layer.to_ascii_uppercase());
            }
        }
        for items in doc.blocks.definitions().values() {
            for it in items {
                if let BlockItem::Layered { layer, .. } = it {
                    used.push(layer.to_ascii_uppercase());
                }
            }
        }
        let layers: Vec<String> = self
            .layer_names()
            .into_iter()
            .filter(|n| {
                let u = n.to_ascii_uppercase();
                u != "0" && u != current && !used.contains(&u)
            })
            .collect();
        for n in &layers {
            self.delete_layer(n);
        }
        let blocks = self
            .session
            .document_mut()
            .map(|d| d.change_blocks(|b| b.purge_unused()))
            .unwrap_or_default();
        if blocks.is_empty() && layers.is_empty() {
            self.log.push("No unused named items found.".to_string());
        } else {
            self.log.push(format!(
                "Purged {} block definition(s) and {} layer(s).",
                blocks.len(),
                layers.len()
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcad_ui::layers_ui::UiEdit;

    #[test]
    fn purge_removes_unused_blocks_and_layers_but_keeps_used_ones() {
        let mut a = App::new();
        a.shell.cad.props.edits.push(UiEdit::NewLayer);
        a.apply_ui_edits();
        for l in ["LINE", "0,0", "5,0", ""] {
            a.submit(l);
        }
        let before: Vec<String> = a.layer_names();
        assert!(
            before.iter().any(|n| n == "Layer1"),
            "{before:?} {:?}",
            a.log
        );
        a.submit("PURGE");
        let after = a.layer_names();
        assert!(
            !after.iter().any(|n| n.eq_ignore_ascii_case("Layer1")),
            "{after:?} {:?}",
            a.log
        );
        assert!(after.iter().any(|n| n == "0"));
        assert!(a.log.iter().any(|l| l.starts_with("Purged")));
        a.submit("PURGE");
        assert!(a.log.iter().any(|l| l.contains("No unused")));
    }
}
