CREATE TABLE posts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    -- Owned by the users service: no FOREIGN KEY across service databases.
    author_id UUID NOT NULL,
    media_key TEXT NOT NULL CHECK (length(trim(media_key)) > 0),
    caption TEXT NOT NULL DEFAULT '' CHECK (length(caption) <= 2200),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Profile page: one author's posts, newest first.
CREATE INDEX posts_author_id_created_at_idx ON posts (author_id, created_at DESC);
