//! What the choices of the Outliner's context menus do: each acts on the row right-clicked,
//! with the selected ones of its kind when it is one of them, in one undo step; a collection
//! added is renamed once its row is built. The linked data's selections act on what the
//! instance shows alone.

use koebi_doc::file::PreviewZone;
use koebi_doc::ops::{self, ClearParent, OpError};
use koebi_doc::{CollectionId, Document, NodeId, Session, transforms};
use koebi_i18n::n_;
use koebi_workspace::EditorId;

use super::super::{View, edit, owner};
use super::{Entry, OPACITIES, On, TAGS, collections, is_group, objects, page_of};
use crate::document::PAGE_SIZES as SIZES;
use crate::editors::blend_modes::BLENDS;
use crate::editors::viewport::Chosen;
use crate::modules::Capabilities;

/// *Define Preview*'s *Whole Page*; *Zone…* is drawn in a viewport.
const WHOLE_PAGE: usize = 0;

/// Carries out `entry` of the menu opened over `on`, or its item `index`, for `editor`, as the
/// document's module allows (`capabilities`). Returns what the window carries out.
pub(super) fn choose(
    view: &mut View,
    (session, capabilities): (&mut Session, Capabilities),
    editor: EditorId,
    on: On,
    entry: Entry,
    index: Option<usize>,
) -> Option<Chosen> {
    match (entry, index, on) {
        (Entry::AddCollection, None, _) => {
            let parent = match on {
                On::Collection(collection, _) => Some(collection),
                _ => None,
            };
            add(view, session, parent, &[], n_!("Add Collection"));
        }
        (
            Entry::Rename,
            None,
            On::Collection(_, key) | On::Page(_, key) | On::Layer(_, key) | On::Node(_, key),
        ) => {
            edit::start_renaming(view, key, capabilities);
        }
        (Entry::IconColor, Some(index), On::Collection(collection, _)) => {
            let &(tag, _) = TAGS.get(index)?;
            let all = session.document().collections();
            // Those tagged so already stay out of the step: choosing their tag changes nothing.
            let targets: Vec<CollectionId> = collections(session, collection)
                .filter(|&target| all.get(target).is_some_and(|c| c.color != tag))
                .collect();
            run(session, n_!("Icon Color"), |document| {
                for &target in &targets {
                    ops::set_collection_color(document, target, tag)?;
                }
                Ok(())
            });
        }
        (Entry::Delete, None, On::Collection(collection, _)) => {
            remove(session, collection, false);
        }
        (Entry::DeleteHierarchy, None, On::Collection(collection, _)) => {
            remove(session, collection, true);
        }
        (Entry::Select | Entry::Deselect, None, On::Object(object, _) | On::Layer(object, _)) => {
            let mut selection = session.selection().clone();
            if entry == Entry::Select {
                let active = selection.active();
                selection.select(object);
                selection.set_active(active);
            } else {
                selection.deselect(object);
            }
            if let Err(error) = session.select(owner(editor), selection) {
                koebi_core::warn!("the outliner's menu could not select: {error:?}");
            }
        }
        (Entry::Selection(action), None, On::Object(object, _) | On::Layer(object, _)) => {
            if !session.selection().contains(object) {
                let mut alone = session.selection().clone();
                alone.clear();
                alone.select(object);
                if let Err(error) = session.select(owner(editor), alone) {
                    koebi_core::warn!("the outliner's menu could not select: {error:?}");
                    return None;
                }
            }
            return Some(Chosen::Operation(action.id));
        }
        (Entry::Operation(action), None, _) => return Some(Chosen::Operation(action.id)),
        (Entry::MoveTo, Some(index), On::Object(object, _)) => {
            let &(to, _) = view.menu.collections.get(index)?;
            move_to(session, object, Some(to), n_!("Move to Collection"));
        }
        (Entry::RemoveFromCollections, None, On::Object(object, _)) => {
            move_to(session, object, None, n_!("Remove from Collections"));
        }
        (Entry::NewCollection, None, On::Object(object, within)) => {
            let targets: Vec<NodeId> = objects(session, object).collect();
            let label = n_!("New Collection from Selection");
            add(view, session, within, &targets, label);
        }
        (Entry::Unparent, None, On::Object(object, _)) => {
            let graph = session.document().graph();
            let children: Vec<NodeId> = objects(session, object)
                .filter(|&object| transforms::parent(graph, object).is_some())
                .collect();
            run(session, n_!("Unparent"), |document| {
                for &child in &children {
                    ops::clear_parent(document, child, ClearParent::KeepTransform)?;
                }
                Ok(())
            });
        }
        (Entry::SelectOriginal | Entry::SelectLinked, None, On::Linked(_, source)) => {
            let mut selection = session.selection().clone();
            selection.clear();
            selection.select(source);
            if entry == Entry::SelectLinked {
                selection.extend(ops::instances_of(session.document(), source));
            }
            if let Err(error) = session.select(owner(editor), selection) {
                koebi_core::warn!("the outliner's menu could not select: {error:?}");
            }
        }
        (Entry::MakeSingle, None, On::Linked(instance, _)) => {
            let document = session.document();
            let instances: Vec<NodeId> = objects(session, instance)
                .filter(|&instance| ops::can_make_single(document, instance))
                .collect();
            run(session, n_!("Make Single"), |document| {
                for &instance in &instances {
                    ops::make_single(document, instance)?;
                }
                Ok(())
            });
        }
        (Entry::BlendMode, Some(index), On::Layer(object, _)) => {
            let &(mode, _) = BLENDS.get(index)?;
            let document = session.document();
            // Those blended so already stay out of the step: choosing their mode changes nothing.
            let targets: Vec<NodeId> = objects(session, object)
                .filter(|&target| {
                    ops::entry_of(document, target).is_some_and(|entry| entry.blend != mode)
                })
                .collect();
            run(session, n_!("Blend Mode"), |document| {
                for &target in &targets {
                    ops::set_blend(document, target, mode)?;
                }
                Ok(())
            });
        }
        (Entry::Opacity, Some(index), On::Layer(object, _)) => {
            let &(value, _) = OPACITIES.get(index)?;
            let document = session.document();
            // Those a link drives stay the link's.
            let targets: Vec<NodeId> = objects(session, object)
                .filter(|&target| ops::opacity(document, target).is_some_and(|now| !now.linked))
                .collect();
            run(session, n_!("Opacity"), |document| {
                for &target in &targets {
                    ops::set_opacity(document, target, value)?;
                }
                Ok(())
            });
        }
        (Entry::Release, None, On::Layer(object, _)) => {
            let targets: Vec<NodeId> = objects(session, object).collect();
            run(session, n_!("Release Layers"), |document| {
                ops::release(document, &targets)
            });
        }
        (Entry::Reset, None, On::Layer(object, _)) => {
            let targets: Vec<NodeId> = objects(session, object).collect();
            run(session, n_!("Reset to Automatic"), |document| {
                ops::reset_to_automatic(document, &targets)
            });
        }
        (Entry::ClipToFirst, None, On::Layer(object, _)) => {
            // As the row right-clicked shows, made the other way for every group.
            let document = session.document();
            let clip = !ops::clips_to_first(document, object);
            let groups: Vec<NodeId> = objects(session, object)
                .filter(|&group| is_group(document, group))
                .collect();
            run(session, n_!("Clip to First Child"), |document| {
                for &group in &groups {
                    ops::set_clip_to_first(document, group, clip)?;
                }
                Ok(())
            });
        }
        (Entry::DefinePreview, Some(WHOLE_PAGE), On::Page(page, _)) => {
            return Some(Chosen::Zone(PreviewZone::Page(page)));
        }
        (Entry::Resize, Some(index), On::Page(page, _)) => {
            let &(_, size) = SIZES.get(index)?;
            run(session, n_!("Resize page"), |document| {
                ops::resize_page(document, page, size)
            });
        }
        (Entry::Clip, None, On::Page(page, _)) => {
            let clipped = page_of(session.document(), page).is_some_and(|(_, clip)| clip);
            run(session, n_!("Clip Contents to Page"), |document| {
                ops::set_page_clip(document, page, !clipped)
            });
        }
        _ => {}
    }
    None
}

/// Runs `change` on the document as one undo step named `label`; what failed leaves the
/// document as it was, and is logged.
fn run(
    session: &mut Session,
    label: &'static str,
    change: impl FnOnce(&mut Document) -> Result<(), OpError>,
) {
    if let Err(error) = session.run(label, change) {
        koebi_core::warn!("the outliner's {label:?} could not run: {error:?}");
    }
}

/// Moves the objects a choice on `object`'s row acts on to collection `to`, out of every
/// other (`None`: out of every collection), in one undo step named `label`.
fn move_to(session: &mut Session, object: NodeId, to: Option<CollectionId>, label: &'static str) {
    let targets: Vec<NodeId> = objects(session, object).collect();
    run(session, label, |document| {
        for &target in &targets {
            ops::move_to_collection(document, target, to)?;
        }
        Ok(())
    });
}

/// Adds a collection inside `parent` (at the top when it is `None` or gone), holding `objects`
/// out of their other collections, in one undo step named `label`; its row is renamed once it
/// is built.
fn add(
    view: &mut View,
    session: &mut Session,
    parent: Option<CollectionId>,
    objects: &[NodeId],
    label: &'static str,
) {
    let document = session.document();
    let parent = parent.filter(|&parent| document.collections().get(parent).is_some());
    let name = ops::new_collection_name(document);
    let added = session.run(label, |document| {
        let added = ops::add_collection(document, &name, parent)?;
        for &object in objects {
            ops::move_to_collection(document, object, Some(added))?;
        }
        Ok::<_, OpError>(added)
    });
    match added {
        Ok(added) => view.menu.added = Some(added),
        Err(error) => koebi_core::warn!("the outliner's {label:?} could not run: {error:?}"),
    }
}

/// Removes the collections a choice on `collection`'s row acts on, with what they hold when
/// `hierarchy`, else moving it up; what is gone leaves the selection, in the same step.
fn remove(session: &mut Session, collection: CollectionId, hierarchy: bool) {
    let targets: Vec<CollectionId> = collections(session, collection).collect();
    let label = if hierarchy {
        n_!("Delete Hierarchy")
    } else {
        n_!("Delete Collection")
    };
    run(session, label, |document| {
        for &target in &targets {
            // Inside another removed with what it holds: gone already.
            if document.collections().get(target).is_none() {
                continue;
            }
            if hierarchy {
                ops::delete_collection_hierarchy(document, target)?;
            } else {
                ops::remove_collection(document, target)?;
            }
        }
        forget_gone(document);
        Ok(())
    });
}

/// Deselects what `document` no longer holds.
fn forget_gone(document: &mut Document) {
    let mut kept = document.selection().clone();
    let gone: Vec<NodeId> = kept
        .objects()
        .iter()
        .copied()
        .filter(|&object| document.graph().node(object).is_none())
        .collect();
    let lost: Vec<CollectionId> = kept
        .collections()
        .iter()
        .copied()
        .filter(|&collection| document.collections().get(collection).is_none())
        .collect();
    if gone.is_empty() && lost.is_empty() {
        return;
    }
    for object in gone {
        kept.deselect(object);
    }
    for collection in lost {
        kept.deselect_collection(collection);
    }
    document.select(kept, n_!("Select"));
}
