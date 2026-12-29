//! What a reader found, as bytes: a file is read away from the window, by another copy of the core.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{ImportWarning, Imported};
use crate::command::{Command, ImportedMaterial, ImportedObject};
use crate::error::CoreError;
use crate::file::{FileError, Parcel, Source, parcel};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Letter {
    objects: Vec<ImportedObject>,
    materials: Vec<ImportedMaterial>,
    group: Option<String>,
    is_placed: bool,
    warnings: Vec<ImportWarning>,
}

impl Imported {
    pub fn to_parcel(&self) -> Result<Parcel, CoreError> {
        let Command::ImportObjects {
            meshes,
            objects,
            materials,
            images,
            group,
        } = &self.command
        else {
            return Err(FileError::UnknownContent(self.command.name().to_owned()).into());
        };
        let letter = Letter {
            objects: objects.clone(),
            materials: materials.clone(),
            group: group.clone(),
            is_placed: self.is_placed,
            warnings: self.warnings.clone(),
        };
        Ok(parcel::wrap_with(letter, meshes, images)?)
    }

    pub fn from_parcel(parcel: impl Source) -> Result<Self, CoreError> {
        let (letter, meshes, images) = parcel::unwrap_with::<Letter>(parcel)?;
        Ok(Self {
            command: Command::ImportObjects {
                meshes: meshes.into_iter().map(Arc::unwrap_or_clone).collect(),
                objects: letter.objects,
                materials: letter.materials,
                images,
                group: letter.group,
            },
            is_placed: letter.is_placed,
            warnings: letter.warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::import_options;
    use super::super::{ExportOptions, import};
    use super::*;
    use crate::document::Document;
    use crate::examples::PIXEL;

    fn imported() -> Imported {
        let options = ExportOptions {
            format: "gltf".into(),
            ..ExportOptions::default()
        };
        let mut document = Document::with_starting_cube().unwrap();
        document.replace_with_test_grid(3).unwrap();
        let file = document.export(&options).unwrap();
        let mut imported = import(&file, &import_options("gltf")).unwrap();
        imported.warnings.push(ImportWarning {
            message_key: "warning.import.materials".into(),
            count: 2,
        });
        if let Command::ImportObjects { images, .. } = &mut imported.command {
            *images = vec![PIXEL.into(), (&PIXEL[..40]).into()];
        }
        imported
    }

    #[test]
    fn arrives_as_it_was_sent() {
        let imported = imported();
        let parcel = imported.to_parcel().unwrap();
        let bytes = parcel.to_vec();
        assert_eq!(bytes.len(), parcel.length());
        assert_eq!(Imported::from_parcel(&bytes[..]).unwrap(), imported);
    }

    #[test]
    fn a_damaged_one_is_refused() {
        let mut parcel = imported().to_parcel().unwrap().to_vec();
        for length in (0..parcel.len()).step_by(7) {
            assert!(
                Imported::from_parcel(&parcel[..length]).is_err(),
                "{length}"
            );
        }
        parcel.push(0);
        assert!(Imported::from_parcel(&parcel[..]).is_err());
        let project = Document::default().to_file(None).unwrap();
        assert!(Imported::from_parcel(&project[..]).is_err());
    }

    #[test]
    fn carries_only_imports() {
        let other = Imported {
            command: Command::SetSelection { objects: vec![] },
            is_placed: true,
            warnings: vec![],
        };
        assert!(other.to_parcel().is_err());
    }
}
