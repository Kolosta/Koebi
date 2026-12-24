//! The rows of an Outliner in Collections mode ([`super`]).
//!
//! - **The project** at the root holds the collections at the top, each listing the
//!   collections inside it first, then its members in alphabetical order; then the objects in
//!   no collection; then the pages. Without collections (the filter's), every object lying
//!   under nothing follows the project, once, in alphabetical order.
//! - **Objects nest under what they lie under** ([`transforms::above`]): their parent, else
//!   their group; nothing when another node drives their Parent input, whose space they lie
//!   in. A group's line is plain, also along children parented to it; any other object's is
//!   dotted. An object shows under what it lies under wherever that shows; in a
//!   collection that holds them both, only there.
//! - **Many to many:** an object in two collections shows in both, as one object: its rows are
//!   selected together.

use koebi_doc::{CollectionId, ColorTag, Document, NodeId, ops, transforms};

use super::{Guide, Kind, MAX_DEPTH, Rows, Target, by_name, identity, kind_of, mix};
use crate::editors::objects::ObjectKind;

impl Rows {
    /// The rows of Collections mode, with `doc`'s `collections` or without them.
    pub(super) fn collections(&mut self, doc: &Document, collections: bool) {
        let graph = doc.graph();
        self.objects.clear();
        self.objects.extend(
            graph
                .nodes()
                .map(koebi_doc::Node::id)
                .filter(|&id| transforms::page_of(graph, id).is_some())
                .map(|id| (id, transforms::above(graph, id))),
        );
        self.below.clear();
        self.below.extend(
            self.objects
                .iter()
                .filter_map(|&(object, above)| Some((above?, object))),
        );
        self.below
            .sort_by(|a, b| a.0.cmp(&b.0).then_with(|| by_name(doc, a.1, b.1)));

        self.push_keyed(
            mix(identity(Target::Project)),
            0,
            Target::Project,
            Kind::Project,
            Guide::Line,
            "",
        );
        let project = self.list[0].key;
        if collections {
            for collection in doc.collections().children(None) {
                self.collection(doc, collection.id, 1, project);
            }
        }
        // The objects that lie under nothing, in no collection when collections list the
        // others.
        let mut loose = core::mem::take(&mut self.listed);
        loose.clear();
        loose.extend(
            self.objects
                .iter()
                .filter(|&&(object, above)| {
                    above.is_none()
                        && (!collections || doc.collections().of(object).next().is_none())
                })
                .map(|&(object, _)| object),
        );
        loose.sort_by(|&a, &b| by_name(doc, a, b));
        for &object in &loose {
            self.object(doc, object, 1, project);
        }
        self.listed = loose;
        for page in ops::pages(doc) {
            let name = graph.node(page).map_or("", |node| node.name.as_str());
            let key = mix(project ^ mix(identity(Target::Page(page))));
            self.push_keyed(key, 1, Target::Page(page), Kind::Page, Guide::Line, name);
        }
    }

    /// The row of `collection` at `depth`, under the row `parent`, then the collections inside
    /// it and its members.
    fn collection(&mut self, doc: &Document, collection: CollectionId, depth: u16, parent: u64) {
        let Some(found) = doc.collections().get(collection) else {
            return;
        };
        let guide = match found.color {
            ColorTag::None => Guide::Line,
            tag => Guide::Tag(tag),
        };
        let key = self.push_under(
            parent,
            depth,
            Target::Collection(collection),
            Kind::Collection(found.color),
            guide,
            &found.name,
        );
        for child in doc.collections().children(Some(collection)) {
            self.collection(doc, child.id, depth + 1, key);
        }
        // Its members on a page, but those under another of its members, which list them.
        let mut members = core::mem::take(&mut self.listed);
        members.clear();
        let graph = doc.graph();
        members.extend(found.members.iter().copied().filter(|&member| {
            transforms::page_of(graph, member).is_some()
                && transforms::above(graph, member)
                    .is_none_or(|above| !found.members.contains(&above))
        }));
        members.sort_by(|&a, &b| by_name(doc, a, b));
        // Objects list no collection: the scratch space goes back once they are listed.
        for &member in &members {
            self.object(doc, member, depth + 1, key);
        }
        self.listed = members;
    }

    /// The row of `object` at `depth`, under the row `parent`, then what lies under it.
    fn object(&mut self, doc: &Document, object: NodeId, depth: u16, parent: u64) {
        if depth > MAX_DEPTH {
            return;
        }
        let graph = doc.graph();
        let Some(node) = graph.node(object) else {
            return;
        };
        let kind = kind_of(doc, object);
        let guide = if kind == Kind::Object(ObjectKind::Group) {
            Guide::Line
        } else {
            Guide::Dotted
        };
        let key = self.push_under(
            parent,
            depth,
            Target::Object(object),
            kind,
            guide,
            &node.name,
        );
        self.parts(doc, object, depth + 1, key);
        let start = self.below.partition_point(|&(above, _)| above < object);
        let end = self.below.partition_point(|&(above, _)| above <= object);
        for index in start..end {
            let child = self.below[index].1;
            self.object(doc, child, depth + 1, key);
        }
    }
}
