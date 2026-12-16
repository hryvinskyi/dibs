//! What keeping members' tokens for the outside tracker needs from the world outside: the tracker,
//! which says whose a token is and what it may do; a cipher, which seals a token for the store and
//! opens it again; the rows the store keeps of sealed tokens; and the tokens the rest of yw acts
//! with in a member's name.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use thiserror::Error;
use time::OffsetDateTime;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::member::ExternalLogin;

use super::store::{StoreError, StoreResult};
use crate::tracker_token::TrackerToken;

/// Whom the tracker says a token signs in as, and the scopes it carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    /// The tracker's login of the token's owner.
    pub login: ExternalLogin,
    /// The scopes, as the tracker reports them; `None` for a token whose scopes it does not
    /// report, such as a fine-grained one.
    pub scopes: Option<Vec<String>>,
}

/// Why the tracker did not say whose a token is. A token it refuses is kept apart from a tracker
/// that could not be asked.
#[derive(Debug, Error)]
pub enum VerifyError {
    /// The tracker answered that the token is not valid.
    #[error("the tracker refused the token")]
    Refused,
    /// The tracker could not be reached, or answered nothing that settles it.
    #[error("the tracker could not be reached")]
    Unreachable(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// The outside tracker, asked about a token.
#[async_trait]
pub trait TokenVerifier: Send + Sync {
    /// Whom `token` signs in as, and its scopes.
    ///
    /// # Errors
    /// [`VerifyError::Refused`] for a token the tracker refuses; [`VerifyError::Unreachable`] when
    /// it cannot be asked.
    async fn whoami(&self, token: &TrackerToken) -> Result<Verified, VerifyError>;
}

/// The id of a key tokens are sealed under: eight bytes derived from the key that tell keys apart
/// and reveal nothing of the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyId([u8; 8]);

impl KeyId {
    /// The id of these bytes.
    pub const fn from_bytes(bytes: [u8; 8]) -> Self {
        Self(bytes)
    }

    /// Its bytes.
    pub const fn as_bytes(&self) -> &[u8; 8] {
        &self.0
    }
}

impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// Whose a sealed token is: a token opens only for the member and project it was sealed for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenOwner {
    /// The project.
    pub project: ProjectId,
    /// The member.
    pub member: MemberId,
}

/// A token as the store keeps it: sealed under a key, with the nonce it was sealed with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedToken {
    /// The id of the key it was sealed under.
    pub key: KeyId,
    /// The nonce, drawn fresh for every seal.
    pub nonce: Vec<u8>,
    /// The sealed token.
    pub ciphertext: Vec<u8>,
}

/// Which stored token a call ran under: the nonce it was sealed with, drawn fresh for every seal,
/// so a token stored in its place is told apart from it. It holds nothing of the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenStamp(Vec<u8>);

impl TokenStamp {
    /// The stamp of the token `sealed` holds.
    pub fn of(sealed: &SealedToken) -> Self {
        Self(sealed.nonce.clone())
    }

    /// The stamp of the token sealed with `nonce`.
    pub const fn from_nonce(nonce: Vec<u8>) -> Self {
        Self(nonce)
    }

    /// The nonce.
    pub fn nonce(&self) -> &[u8] {
        &self.0
    }
}

/// A member's usable token, with the stamp of the stored token it was opened from.
#[derive(Debug, Clone)]
pub struct UsableToken {
    /// The token.
    pub token: TrackerToken,
    /// Which stored token it is.
    pub stamp: TokenStamp,
}

/// Why a token could not be sealed.
#[derive(Debug, Error)]
#[error("the token could not be encrypted")]
pub struct SealError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

/// Seals tokens for the store under one key, and opens them again.
pub trait TokenSealer: Send + Sync {
    /// The id of the key it seals under.
    fn key(&self) -> KeyId;

    /// `token`, sealed for `owner` under the key, with a nonce of its own.
    ///
    /// # Errors
    /// [`SealError`] when no nonce could be drawn or the cipher failed.
    fn seal(&self, token: &TrackerToken, owner: TokenOwner) -> Result<SealedToken, SealError>;

    /// The token `sealed` holds, or `None` when it does not open under the key for `owner`: sealed
    /// under another key, for another member or project, or changed since.
    fn open(&self, sealed: &SealedToken, owner: TokenOwner) -> Option<TrackerToken>;
}

/// The cipher and the tracker a server that keeps tokens works with.
#[derive(Clone)]
pub struct TokenTools {
    /// Seals and opens the tokens.
    pub sealer: Arc<dyn TokenSealer>,
    /// Says whose a token is.
    pub verifier: Arc<dyn TokenVerifier>,
}

/// Whether the server keeps members' tokens for the tracker.
#[derive(Clone)]
pub enum TrackerTokens {
    /// It keeps none, for this reason.
    Off(TrackerOff),
    /// It keeps them, with these.
    On(TokenTools),
}

impl TrackerTokens {
    /// The tools, or why there are none.
    ///
    /// # Errors
    /// The reason the server keeps no tokens.
    pub fn tools(&self) -> Result<&TokenTools, TrackerOff> {
        match self {
            Self::On(tools) => Ok(tools),
            Self::Off(off) => Err(*off),
        }
    }
}

/// Why a server keeps no tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TrackerOff {
    /// No key to seal them under was configured.
    #[error(
        "this server keeps no GitHub tokens: its operator has not given it a key in YW_TOKEN_KEY_FILE"
    )]
    NoKey,
    /// The key is there, but the server cannot ask GitHub whose a token is.
    #[error("this server keeps no GitHub tokens: it cannot check a token with GitHub")]
    NoVerifier,
}

/// Why a stored token is not used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusedReason {
    /// The tracker refused it.
    Refused,
    /// The tracker took it but said it may not do what was asked.
    MissingPermission,
    /// It does not open: it was sealed under another key, or changed since.
    Unreadable,
}

impl RefusedReason {
    /// Every reason.
    pub const ALL: [Self; 3] = [Self::Refused, Self::MissingPermission, Self::Unreadable];

    /// Its stable name, as the store keeps it and answers show it.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::MissingPermission => "missing_permission",
            Self::Unreadable => "unreadable",
        }
    }

    /// The reason of this name.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.key() == key)
    }
}

/// When a stored token was found not usable, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenRefusal {
    /// When.
    pub at: OffsetDateTime,
    /// Why.
    pub reason: RefusedReason,
}

/// A member's token as the store keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredTrackerToken {
    /// Whose it is.
    pub member: MemberId,
    /// The token, sealed.
    pub sealed: SealedToken,
    /// The tracker's login it signs in as.
    pub login: ExternalLogin,
    /// Its scopes as the tracker reported them when it was set; `None` when it reports none.
    pub scopes: Option<Vec<String>>,
    /// When it was set.
    pub set_at: OffsetDateTime,
    /// When it was last used, at most a minute late.
    pub last_used_at: Option<OffsetDateTime>,
    /// When it was found not usable, and why; `None` while it is usable.
    pub refused: Option<TokenRefusal>,
}

/// The members' sealed tokens. A member has one at most, and a login is stored by one member of a
/// project at most, its case aside.
#[async_trait]
pub trait TrackerTokenRows: Send {
    /// Stores the member's token in place of the one they had, whose use and refusal go with it.
    ///
    /// # Errors
    /// [`StoreError::Duplicate`] when another member of the project stores the same login.
    async fn put_tracker_token(
        &mut self,
        project: ProjectId,
        token: &StoredTrackerToken,
    ) -> StoreResult<()>;
    /// The member's token.
    async fn tracker_token(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Option<StoredTrackerToken>>;
    /// Every token of the project, ordered by member.
    async fn tracker_tokens(&mut self, project: ProjectId) -> StoreResult<Vec<StoredTrackerToken>>;
    /// The member who stores a token of this login, its case aside.
    async fn tracker_token_holder(
        &mut self,
        project: ProjectId,
        login: &ExternalLogin,
    ) -> StoreResult<Option<MemberId>>;
    /// Records that the member's token was used at `at`.
    async fn mark_tracker_token_used(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<()>;
    /// Marks the member's token not usable, when it is still the one `used` stamps; `true` only
    /// when it was usable until now. A token refused before keeps its first refusal, and one stored
    /// in its place is left as it is.
    async fn mark_tracker_token_refused(
        &mut self,
        project: ProjectId,
        member: MemberId,
        used: &TokenStamp,
        refusal: &TokenRefusal,
    ) -> StoreResult<bool>;
    /// Deletes the member's token; `true` when there was one.
    async fn delete_tracker_token(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<bool>;
}

/// Why the tokens could not be read or marked.
#[derive(Debug, Error)]
pub enum CredentialsError {
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The member could not be told that their token needs replacing.
    #[error("the member could not be told about their token")]
    Telling(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// The tokens yw acts on the tracker with, in each member's name.
#[async_trait]
pub trait TrackerCredentials: Send + Sync {
    /// The member's usable token, with the stamp of the stored token it is: `None` when the server
    /// keeps no tokens, the member stores none, or theirs was refused or does not open. A token
    /// found not to open is marked so, and its member told, the first time.
    ///
    /// # Errors
    /// [`CredentialsError`] when the store fails or the member cannot be told.
    async fn usable_token(
        &self,
        project: ProjectId,
        member: MemberId,
    ) -> Result<Option<UsableToken>, CredentialsError>;

    /// Whether `used`, a token opened earlier, is still the member's usable one. A run that makes
    /// many writes under one token asks before each: its member may have deleted or replaced it.
    ///
    /// # Errors
    /// [`CredentialsError`], as [`usable_token`](Self::usable_token).
    async fn is_still_usable(
        &self,
        project: ProjectId,
        member: MemberId,
        used: &TokenStamp,
    ) -> Result<bool, CredentialsError> {
        let stored = self.usable_token(project, member).await?;
        Ok(stored.is_some_and(|stored| stored.stamp == *used))
    }

    /// The tracker's login the member's stored token signs in as, usable or not.
    ///
    /// # Errors
    /// [`CredentialsError::Store`] when the store fails.
    async fn login_of(
        &self,
        project: ProjectId,
        member: MemberId,
    ) -> Result<Option<ExternalLogin>, CredentialsError>;

    /// Marks the member's token not usable, for `reason`, when it is still the stored token `used`
    /// stamps, the one the refused call ran under; a token the member stored since is left usable.
    /// The first time, yw tells the member in one message. Storing a new token clears it.
    ///
    /// # Errors
    /// [`CredentialsError`] when the store fails or the member cannot be told.
    async fn mark_token_refused(
        &self,
        project: ProjectId,
        member: MemberId,
        used: &TokenStamp,
        at: OffsetDateTime,
        reason: RefusedReason,
    ) -> Result<(), CredentialsError>;

    /// Records that the member's token was used at `at`. It writes at most once a minute for a
    /// member: a use within a minute of the last one recorded is not written.
    ///
    /// # Errors
    /// [`CredentialsError::Store`] when the store fails.
    async fn mark_used(
        &self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> Result<(), CredentialsError>;
}
