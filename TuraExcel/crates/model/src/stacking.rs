//! The order a sheet's drawn objects are stacked in: later ones cover earlier ones, whatever
//! their kinds. `Sheet::stack` has it by id, as far as it says more than the lists of the objects
//! do. New objects need no entry: what isn't in it lies over what is, in the order it was made.

use std::collections::HashMap;

use crate::features::{ObjKind, ObjRef, ShapeKind};
use crate::sheet::Sheet;

/// Where a drawn object of a sheet is: its place in the list of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjAt {
    Chart(usize),
    Image(usize),
    Shape(usize),
    Slicer(usize),
    Control(usize),
    /// Among the objects that are kept without being shown (`Preserved::groups`).
    Kept(usize),
}

/// The place each id has in `ids`.
fn places(ids: &[u32]) -> HashMap<u32, usize> {
    let mut places = HashMap::with_capacity(ids.len());
    for (place, id) in ids.iter().enumerate() {
        places.entry(*id).or_insert(place);
    }
    places
}

impl Sheet {
    /// The ids of the sheet's objects and where they are, from the back to the front.
    pub fn stacked(&self) -> Vec<(u32, ObjAt)> {
        fn list<T>(items: &[T], id: impl Fn(&T) -> u32, at: impl Fn(usize) -> ObjAt) -> Vec<(u32, ObjAt)> {
            items.iter().enumerate().map(|(i, item)| (id(item), at(i))).collect()
        }
        let kept = self.preserved.as_deref().map(|p| p.groups.as_slice()).unwrap_or_default();
        let lists = [
            list(&self.charts, |o| o.id, ObjAt::Chart),
            list(&self.images, |o| o.id, ObjAt::Image),
            list(&self.shapes, |o| o.id, ObjAt::Shape),
            list(&self.slicers, |o| o.id, ObjAt::Slicer),
            list(&self.controls, |o| o.id, ObjAt::Control),
            list(kept, |o| o.id, ObjAt::Kept),
        ];
        let places = places(&self.stack);
        let (mut out, mut new) = (vec![], vec![]);
        for list in lists {
            let (placed, rest): (Vec<_>, Vec<_>) = list.into_iter().partition(|(id, _)| places.contains_key(id));
            out.extend(placed);
            new.push(rest.into_iter().peekable());
        }
        out.sort_by_key(|(id, _)| places.get(id));
        // Ids are given in turn; a list has its own order where that is another one.
        while let Some(next) = new.iter_mut().filter_map(|list| Some((list.peek()?.0, list))).min_by_key(|(id, _)| *id) {
            out.extend(next.1.next());
        }
        out
    }

    /// Stacks the sheet's objects in the order `ids` has them, from the back to the front, and
    /// the list of each kind with them. Those it hasn't come last.
    pub fn restack(&mut self, ids: Vec<u32>) {
        self.stack = ids;
        self.sort_objects();
    }

    /// Brings the list of each kind into the order of the stack, or else that of the ids.
    pub fn sort_objects(&mut self) {
        let places = places(&self.stack);
        let place = |id: u32| if places.is_empty() { id as usize } else { places.get(&id).copied().unwrap_or(usize::MAX) };
        self.charts.sort_by_key(|o| place(o.id));
        self.images.sort_by_key(|o| place(o.id));
        self.shapes.sort_by_key(|o| place(o.id));
        self.slicers.sort_by_key(|o| place(o.id));
        self.controls.sort_by_key(|o| place(o.id));
    }

    /// Moves the object `o` one step `forward` or back among the objects of every kind, or as
    /// far as that goes. False when there is no such object.
    pub fn arrange(&mut self, o: ObjRef, forward: bool, all_the_way: bool) -> bool {
        let order = self.stacked();
        let is = |at: ObjAt| match at {
            ObjAt::Chart(_) => o.kind == ObjKind::Chart,
            ObjAt::Image(_) => o.kind == ObjKind::Image,
            ObjAt::Shape(i) => {
                o.kind == ObjKind::Shape || (o.kind == ObjKind::Equation && self.shapes.get(i).is_some_and(|s| s.kind == ShapeKind::Equation))
            }
            ObjAt::Slicer(_) => o.kind == ObjKind::Slicer,
            ObjAt::Control(_) => o.kind == ObjKind::Control,
            ObjAt::Kept(_) => false,
        };
        let Some(from) = order.iter().position(|(id, at)| *id == o.id && is(*at)) else { return false };
        let mut ids: Vec<u32> = order.into_iter().map(|(id, _)| id).collect();
        let id = ids.remove(from);
        let to = match (forward, all_the_way) {
            (true, true) => ids.len(),
            (false, true) => 0,
            (true, false) => (from + 1).min(ids.len()),
            (false, false) => from.saturating_sub(1),
        };
        ids.insert(to, id);
        self.restack(ids);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::{FormControl, Image};

    fn image(id: u32) -> Image {
        serde_json::from_value(serde_json::json!({
            "id": id, "data": "", "mime": "", "alt": "",
            "anchor": {"cell": {"row": 0, "col": 0}, "dx": 0.0, "dy": 0.0, "width": 1.0, "height": 1.0}
        }))
        .unwrap()
    }

    fn ids(sheet: &Sheet) -> Vec<u32> {
        sheet.stacked().into_iter().map(|(id, _)| id).collect()
    }

    /// Two pictures and two controls, made in turn.
    fn sheet() -> Sheet {
        let mut s = Sheet::new("S");
        s.images.extend([image(1), image(3)]);
        s.controls.extend([2, 4].map(|id| FormControl { id, ..Default::default() }));
        s
    }

    #[test]
    fn objects_lie_in_the_order_they_were_made_unless_their_list_has_another() {
        let mut s = sheet();
        assert_eq!(ids(&s), [1, 2, 3, 4]);
        s.images.reverse();
        let order = ids(&s);
        let at = |id| order.iter().position(|o| *o == id);
        assert!(at(3) < at(1) && at(2) < at(4), "{order:?}");
        assert_eq!(order.len(), 4);
    }

    #[test]
    fn objects_with_one_id_are_all_there_wherever_they_lie() {
        let mut s = sheet();
        s.images.push(image(2));
        assert_eq!(s.stacked().len(), 5);
        assert!(s.arrange(ObjRef::new(ObjKind::Control, 2), true, true));
        assert_eq!(s.stacked().len(), 5);
        assert_eq!((s.images.len(), s.controls.len()), (3, 2));
    }

    #[test]
    fn arranging_goes_over_every_kind_and_new_objects_come_last() {
        let mut s = sheet();
        assert!(!s.arrange(ObjRef::new(ObjKind::Chart, 1), true, true), "a picture's id is no chart");
        assert!(s.arrange(ObjRef::new(ObjKind::Image, 1), true, true));
        assert!(s.arrange(ObjRef::new(ObjKind::Control, 4), false, false));
        assert_eq!(ids(&s), [2, 4, 3, 1]);
        assert_eq!(s.images.iter().map(|i| i.id).collect::<Vec<_>>(), [3, 1], "its list has the same order");
        s.images.push(image(5));
        s.controls.push(FormControl { id: 6, ..Default::default() });
        assert_eq!(ids(&s), [2, 4, 3, 1, 5, 6]);
        s.images.retain(|i| i.id != 3);
        assert_eq!(ids(&s), [2, 4, 1, 5, 6]);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(ids(&serde_json::from_value(json.clone()).unwrap()), ids(&s));
        // One saved before there was an order between kinds.
        let mut old = json;
        old.as_object_mut().unwrap().remove("stack");
        assert_eq!(ids(&serde_json::from_value(old).unwrap()).len(), 5);
    }
}
