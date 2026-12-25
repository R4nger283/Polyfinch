//! What a window has to hear about the objects after a change. With thousands of them, all that
//! there is to say about all of them is megabytes of text, and most changes are about one.

use serde::{Deserialize, Serialize};

use crate::document::{Document, ObjectId, ObjectInfo};
use crate::error::CoreError;

/// What is different from the last time.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct ObjectUpdate {
    /// New ones and those that are not as they were. The list is in the order of the ids.
    pub changed: Vec<ObjectInfo>,
    pub gone: Vec<ObjectId>,
}

/// What a window knows about the objects because it has asked before.
#[derive(Debug, Default)]
pub struct Listed {
    infos: Vec<ObjectInfo>,
}

impl Listed {
    /// Everything is looked at and only the answer is short: what one object looks like can
    /// depend on many others, so nobody has to say what a change may have touched.
    pub fn update(&mut self, document: &Document) -> Result<ObjectUpdate, CoreError> {
        let infos = document.object_infos()?;
        let mut update = ObjectUpdate::default();
        let mut before = self.infos.iter().peekable();
        for info in &infos {
            while let Some(gone) = before.next_if(|old| old.id < info.id) {
                update.gone.push(gone.id);
            }
            if before.next_if(|old| old.id == info.id) != Some(info) {
                update.changed.push(info.clone());
            }
        }
        update.gone.extend(before.map(|old| old.id));
        self.infos = infos;
        Ok(update)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::session::Session;
    use crate::shapes::Shape;

    fn add(session: &mut Session, x: f32) -> ObjectId {
        // All different: equal ones are drawn as the first of them, so they depend on it.
        let shape = Shape::Cube { size: 1.0 + x };
        let position = [x, 0.0, 0.0];
        let add = Command::AddObject { shape, position };
        session.execute(add).unwrap();
        *session.document().selection().first().unwrap()
    }

    fn ids(update: &ObjectUpdate) -> (Vec<ObjectId>, Vec<ObjectId>) {
        let changed = update.changed.iter().map(|info| info.id);
        (changed.collect(), update.gone.clone())
    }

    #[test]
    fn only_what_is_different_is_said() {
        let mut session = Session::new(Document::default());
        let mut listed = Listed::default();
        let [a, b, c] = [0.0, 2.0, 4.0].map(|x| add(&mut session, x));
        let mut say = |session: &Session| ids(&listed.update(session.document()).unwrap());
        assert_eq!(say(&session), (vec![a, b, c], vec![]));
        assert_eq!(say(&session), (vec![], vec![]));

        let (objects, offset) = (vec![b], [0.0, 0.0, 1.0]);
        session
            .execute(Command::MoveObjects { objects, offset })
            .unwrap();
        // The new one is selected, and `c` no longer is.
        assert_eq!(say(&session), (vec![b], vec![]));
        let d = add(&mut session, 6.0);
        assert_eq!(say(&session), (vec![c, d], vec![]));

        let objects = vec![a, c];
        session.execute(Command::DeleteObjects { objects }).unwrap();
        assert_eq!(say(&session), (vec![], vec![a, c]));
        session.undo().unwrap();
        assert_eq!(say(&session), (vec![a, c], vec![]));
        session.reset(Document::default());
        assert_eq!(say(&session), (vec![], vec![a, b, c, d]));
    }
}
