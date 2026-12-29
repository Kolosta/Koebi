//! The room a node's rows ask for: each row's label or field, measured once per pass for the
//! rows nodes of a kind share ([`Widths`]).

use koebi_doc::{KindFamily, KindRef, Node, NodeKind};
use koebi_ui::Ui;

use super::super::data_type;
use super::super::fields::{self, Field, Width};
use super::super::style::Style;
use super::{Row, input_name, output_name};
use crate::editors::lengths::Lengths;

/// The room `row` of `node` asks for inside the node's padding: its label's, or its field's.
fn width(ui: &mut Ui<'_>, node: &Node, row: &Row, lengths: Lengths, style: &Style) -> Width {
    let font = &ui.styles().text.label;
    let kind = node.kind();
    match *row {
        Row::Output(index) => {
            Width::Row(ui.text_width(output_name(kind, index).unwrap_or_default(), font))
        }
        Row::Input { input, field, .. } => {
            let name = input_name(kind, input).unwrap_or_default();
            match field {
                Some(field) => fields::width(ui, field, name, lengths, style),
                None => Width::Row(ui.text_width(name, font)),
            }
        }
        Row::Type => Width::Row(
            data_type::family_of(kind).map_or(0.0, |family| data_type::width(ui, family, style)),
        ),
        Row::Preview { look, .. } => {
            Width::Row(super::super::preview::width(ui, look, lengths, style))
        }
    }
}

/// The widths of the rows with a field measured in one pass over the nodes, by kind and input:
/// the nodes of a kind of the application share each such row's label and field, so a row is
/// measured once for all of them, which formats a sample value. The Type rows of a family's
/// nodes share theirs.
#[derive(Clone, Debug, Default)]
pub(in super::super) struct Widths {
    /// The kind, the input and its field, and the width measured.
    known: Vec<(&'static NodeKind, usize, Field, Width)>,
    /// The family, and the width of its Type row.
    types: Vec<(&'static KindFamily, Width)>,
}

impl Widths {
    /// Forgets the widths: another pass, which may measure them otherwise.
    pub(in super::super) fn clear(&mut self) {
        self.known.clear();
        self.types.clear();
    }

    /// The room `row` of `node` asks for inside the node's padding, as [`width`] measures it.
    pub(in super::super) fn of(
        &mut self,
        ui: &mut Ui<'_>,
        (node, row): (&Node, &Row),
        lengths: Lengths,
        style: &Style,
    ) -> Width {
        if *row == Row::Type
            && let Some(family) = data_type::family_of(node.kind())
        {
            let known = (self.types.iter()).find(|&&(of, _)| of.name == family.name);
            if let Some(&(_, width)) = known {
                return width;
            }
            let measured = width(ui, node, row, lengths, style);
            self.types.push((family, measured));
            return measured;
        }
        let (
            KindRef::Static(kind),
            &Row::Input {
                input,
                field: Some(field),
                ..
            },
        ) = (node.kind(), row)
        else {
            return width(ui, node, row, lengths, style);
        };
        let known = (self.known.iter())
            .find(|&&(of, at, shown, _)| of.id == kind.id && at == input && shown == field);
        if let Some(&(.., width)) = known {
            return width;
        }
        let measured = width(ui, node, row, lengths, style);
        self.known.push((kind, input, field, measured));
        measured
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::{Graph, Quantity, SocketType};

    use super::super::rows_of;
    use super::*;

    #[test]
    fn rows_measured_once_per_kind_are_as_wide_as_measured_each_time_in_every_language() {
        use koebi_doc::{GroupSocket, Interface, UnitSystem, kinds};
        use koebi_render::Scene;
        use koebi_ui::{Input, Styles, UiState};

        let design =
            koebi_design::DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let (styles, style) = (Styles::resolve(&design), Style::resolve(&design));
        let mut state = UiState::new();
        state.set_fonts(koebi_text::Fonts::with_embedded());
        let (input, mut scene) = (Input::new(), Scene::new());
        // Every kind twice, inputs of one place sharing fields under other names among them, and
        // a group's node, whose sockets are named by the group.
        let mut graph = Graph::new();
        for &kind in kinds::ALL {
            graph.add_kind(kind);
            graph.add_kind(kind);
        }
        let interface = Interface {
            inputs: vec![GroupSocket {
                name: "Size".into(),
                ty: SocketType::Float,
                quantity: Quantity::Length,
            }],
            outputs: Vec::new(),
        };
        let group = graph.add_group("Badge", interface);
        graph.use_group(group).expect("a use");
        let lengths = Lengths::system(UnitSystem::Metric);
        let mut rows = Vec::new();
        for language in koebi_i18n::languages() {
            koebi_i18n::with_language(language, || {
                let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
                let mut widths = Widths::default();
                for node in graph.nodes() {
                    rows.clear();
                    rows_of((&graph, true), node, true, &mut rows);
                    for row in &rows {
                        let once = widths.of(&mut ui, (node, row), lengths, &style);
                        let each = width(&mut ui, node, row, lengths, &style);
                        assert_eq!(once, each, "{} {row:?} in {}", node.name, language.code());
                    }
                }
                assert!(widths.known.len() > 10, "few rows measured once");
            });
        }
    }
}
