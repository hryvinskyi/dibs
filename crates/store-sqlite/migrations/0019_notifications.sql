-- What dibs tells members outside their sessions: the channels each member confirmed, the
-- notifications made for them, and the sending of each notification on each channel. Times are
-- nanoseconds since the Unix epoch. Nothing here holds a confirmation code itself, only its hash.

-- A member's channel of one kind (`slack`, `telegram` or `email`), one per member and kind.
-- `state` is where it stands:
--   `pending`: waiting for the member to give back the code whose hash is `code_hash`, valid until
--     `expires_at`, with `tries_used` wrong codes entered so far. `address` is where the code was
--     sent; it is null for a Telegram link, whose chat is learned from the message that carries
--     the code.
--   `confirmed`: dibs tells the member at `address`, confirmed at `at`.
--   `broken`: the channel answered that `address` is gone, at `at`, for `reason` (a short category
--     dibs wrote); nothing goes there until the member sets it again.
-- `created_at` is when the current code was drawn.
CREATE TABLE notify_channels (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('slack', 'telegram', 'email')),
    state TEXT NOT NULL CHECK (state IN ('pending', 'confirmed', 'broken')),
    address TEXT,
    code_hash TEXT,
    expires_at INTEGER,
    tries_used INTEGER CHECK (tries_used IS NULL OR tries_used >= 0),
    at INTEGER,
    reason TEXT,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, member_id, kind),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    CHECK ((state = 'pending') = (code_hash IS NOT NULL AND expires_at IS NOT NULL
        AND tries_used IS NOT NULL)),
    CHECK ((state = 'pending') = (at IS NULL)),
    CHECK (state = 'pending' OR address IS NOT NULL),
    CHECK ((state = 'broken') = (reason IS NOT NULL))
) STRICT;

-- One bot serves every project, so a code given back to it is looked up by its hash across
-- projects: at most one pending channel has a given code.
CREATE UNIQUE INDEX notify_channels_by_code ON notify_channels (code_hash)
    WHERE state = 'pending';

-- The Telegram links that wait for their code, which decide whether the bot is read at all.
CREATE INDEX notify_links_pending ON notify_channels (expires_at)
    WHERE state = 'pending' AND kind = 'telegram';

-- When dibs last drew a code for a member's channel of one kind, so that a code goes to an address
-- at most once in a while whatever became of the channel since: a channel removed, ended by wrong
-- codes, confirmed or broken leaves this row as it was. It goes with the member's channels.
CREATE TABLE notify_code_clock (
    project_id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('slack', 'telegram', 'email')),
    drawn_at INTEGER NOT NULL,
    PRIMARY KEY (project_id, member_id, kind),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED
) STRICT;

-- One thing a member is told about: `subject` is `message:<id>` for a raised message or
-- `escalation:<id>` for an escalation, by its message; one notification per member and subject.
-- It belongs to the conversation `thread_id` and goes with it. `state` is `pending` while it is
-- still to be sent, `withdrawn` when what it tells about was seen or settled first, and `done` when
-- every channel's send is over; `settled_at` is when it left `pending`, null while it has not.
CREATE TABLE notifications (
    project_id INTEGER NOT NULL,
    id INTEGER NOT NULL,
    member_id INTEGER NOT NULL,
    subject TEXT NOT NULL,
    thread_id INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'withdrawn', 'done')),
    settled_at INTEGER,
    PRIMARY KEY (project_id, id),
    UNIQUE (project_id, member_id, subject),
    FOREIGN KEY (project_id, member_id) REFERENCES members (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (project_id, thread_id) REFERENCES threads (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    CHECK ((state = 'pending') = (settled_at IS NULL))
) STRICT;

-- The notifications still to be sent, which the sweep reads every pass.
CREATE INDEX notifications_pending ON notifications (project_id, created_at)
    WHERE state = 'pending';

-- The notifications of one conversation, for removing them with it.
CREATE INDEX notifications_by_thread ON notifications (project_id, thread_id);

-- The settled notifications by when they were settled, for removing those past their date.
CREATE INDEX notifications_settled ON notifications (project_id, settled_at)
    WHERE state <> 'pending';

-- The sending of one notification on the member's channel of one kind, one per notification and
-- kind. `state` is `pending` while it is to be tried again at `next_attempt_at`, `sent` when it
-- went out at `at` in the message `batch_id`, and `failed` when it was given up at `at` for
-- `reason` (a short category dibs wrote, never the channel's text). `attempts` counts the tries.
CREATE TABLE notification_sends (
    project_id INTEGER NOT NULL,
    notification_id INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('slack', 'telegram', 'email')),
    state TEXT NOT NULL CHECK (state IN ('pending', 'sent', 'failed')),
    attempts INTEGER NOT NULL CHECK (attempts >= 0),
    next_attempt_at INTEGER NOT NULL,
    at INTEGER,
    batch_id INTEGER,
    reason TEXT,
    PRIMARY KEY (project_id, notification_id, kind),
    FOREIGN KEY (project_id, notification_id) REFERENCES notifications (project_id, id)
        DEFERRABLE INITIALLY DEFERRED,
    CHECK ((state = 'pending') = (at IS NULL)),
    CHECK ((state = 'sent') = (batch_id IS NOT NULL)),
    CHECK ((state = 'failed') = (reason IS NOT NULL))
) STRICT;

-- The pending sends by when they are due, of every project, which the sender reads every pass.
CREATE INDEX notification_sends_due ON notification_sends (next_attempt_at)
    WHERE state = 'pending';

-- The raised messages of a project by time, for finding those a member may be told about.
CREATE INDEX messages_raised ON messages (project_id, created_at)
    WHERE importance IN ('high', 'urgent');
