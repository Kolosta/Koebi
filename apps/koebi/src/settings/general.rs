//! Settings > General: how documents are saved, and the documents opened last.

use koebi_core::{Rect, Vec2};
use koebi_ui::{Button, Checkbox, Ui, WidgetId};

use super::Stack;
use crate::files::FileOptions;
use koebi_i18n::tr;

const ID: WidgetId = WidgetId::new("settings-general");

/// Shows the General page down `stack`, changing `files`.
pub(super) fn show(ui: &mut Ui<'_>, stack: &mut Stack, files: &mut FileOptions) {
    let row = ui.styles().button.height;
    let gap = stack.gap;
    let line = |stack: &Stack, height: f32| {
        Rect::from_min_max(
            Vec2::new(stack.left, stack.y),
            Vec2::new(stack.right, stack.y + height),
        )
    };
    ui.section_title(line(stack, row), tr("Documents"));
    stack.y += row + gap;
    let mut backup = files.backup;
    let checkbox = Checkbox::new(ID.with(1), &mut backup)
        .label(tr("Keep the previous version when saving"))
        .description(tr(
            "Saving renames the previous version of a document to its name followed by .bak, beside it.",
        ));
    let height = checkbox.size(ui).y;
    checkbox.show(ui, line(stack, height));
    files.set_backup(backup);
    stack.y += height + gap;
    let clear = Button::new(ID.with(2))
        .label(tr("Clear Recent Documents"))
        .enabled(!files.recent().is_empty());
    let width = clear.size(ui).x;
    let rect = Rect::from_origin_size(Vec2::new(stack.left, stack.y), Vec2::new(width, row));
    if clear.show(ui, rect).clicked {
        files.clear_recent();
    }
    stack.y += row + gap;
}
