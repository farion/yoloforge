use super::*;

/// Only the inactive variant is stored here. `images` is always the exact
/// selection used by the existing validation and submission mechanisms.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardImageAlternative {
    pub index: usize,
    pub image: PromptImage,
    pub original_selected: bool,
}

impl TaskDraft {
    pub(crate) fn add_clipboard_image(&mut self, jpeg: PromptImage, original: PromptImage) {
        self.clipboard_images.push(ClipboardImageAlternative {
            index: self.images.len(),
            image: original,
            original_selected: false,
        });
        self.images.push(jpeg);
    }

    pub(crate) fn select_clipboard_original(&mut self, index: usize, original: bool) -> bool {
        ClipboardImageAlternative::select(
            &mut self.clipboard_images,
            &mut self.images,
            index,
            original,
        )
    }

    pub(crate) fn remove_image(&mut self, index: usize) {
        self.images.remove(index);
        ClipboardImageAlternative::remove(&mut self.clipboard_images, index);
    }
}

impl ClipboardImageAlternative {
    pub(crate) fn select(
        alternatives: &mut [Self],
        images: &mut [PromptImage],
        index: usize,
        original: bool,
    ) -> bool {
        let Some(alternative) = alternatives
            .iter_mut()
            .find(|alternative| alternative.index == index)
        else {
            return false;
        };
        if alternative.original_selected == original {
            return false;
        }
        let Some(image) = images.get_mut(index) else {
            return false;
        };
        std::mem::swap(image, &mut alternative.image);
        alternative.original_selected = original;
        true
    }

    pub(crate) fn remove(alternatives: &mut Vec<Self>, index: usize) {
        alternatives.retain_mut(|alternative| {
            if alternative.index == index {
                return false;
            }
            if alternative.index > index {
                alternative.index -= 1;
            }
            true
        });
    }
}
