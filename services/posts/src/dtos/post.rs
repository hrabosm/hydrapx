use serde::Deserialize;
use uuid::Uuid;
use validator::Validate;

#[derive(Deserialize, Validate)]
pub struct CreatePost {
    pub author_id: Uuid,
    pub media_key: String,
    #[validate(length(min = 0, max = 2200))]
    pub caption: String,
}

#[derive(Deserialize, Validate)]
pub struct UpdatePost {
    #[validate(length(min = 0, max = 2200))]
    pub caption: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX_CAPTION_CHARS: usize = 2200;

    fn create_post(caption: &str) -> CreatePost {
        CreatePost {
            author_id: Uuid::nil(),
            media_key: "test_media_key".to_string(),
            caption: caption.to_string(),
        }
    }

    fn update_post(caption: &str) -> UpdatePost {
        UpdatePost {
            caption: caption.to_string(),
        }
    }

    // --- CreatePost ---

    #[test]
    fn create_accepts_empty_caption() {
        assert!(create_post("").validate().is_ok());
    }

    #[test]
    fn create_accepts_whitespace_only_caption() {
        assert!(create_post("   \t\n").validate().is_ok());
    }

    #[test]
    fn create_accepts_regular_caption() {
        assert!(
            create_post("Sunset at the lake 🌅 #nofilter")
                .validate()
                .is_ok()
        );
    }

    #[test]
    fn create_accepts_caption_at_max_length() {
        let caption = "a".repeat(MAX_CAPTION_CHARS);
        assert!(create_post(&caption).validate().is_ok());
    }

    #[test]
    fn create_rejects_caption_over_max_length() {
        let caption = "a".repeat(MAX_CAPTION_CHARS + 1);
        assert!(create_post(&caption).validate().is_err());
    }

    #[test]
    fn create_counts_multibyte_characters_not_bytes() {
        let at_max = "🌅".repeat(MAX_CAPTION_CHARS);
        let over_max = "🌅".repeat(MAX_CAPTION_CHARS + 1);

        assert!(create_post(&at_max).validate().is_ok());
        assert!(create_post(&over_max).validate().is_err());
    }

    // --- UpdatePost ---

    #[test]
    fn update_accepts_empty_caption() {
        assert!(update_post("").validate().is_ok());
    }

    #[test]
    fn update_accepts_caption_at_max_length() {
        let caption = "a".repeat(MAX_CAPTION_CHARS);
        assert!(update_post(&caption).validate().is_ok());
    }

    #[test]
    fn update_rejects_caption_over_max_length() {
        let caption = "a".repeat(MAX_CAPTION_CHARS + 1);
        assert!(update_post(&caption).validate().is_err());
    }
}
