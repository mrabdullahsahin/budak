use serde::Serialize;

/// `kind` lets the interface show a translated hint; `message` is the raw detail.
#[derive(Debug, Clone, Serialize)]
pub struct AppError {
    pub kind: Kind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Git,
    GitMissing,
    /// Another program is changing the repository.
    Locked,
    NoIdentity,
    NoAccess,
    NoRemote,
    NoUpstream,
    Detached,
    /// The server has commits this computer does not have.
    Rejected,
    Diverged,
    Uncommitted,
    /// Changes that are not staged would be left out.
    NotStaged,
    /// Others may have these commits already.
    Shared,
    /// A merge would be flattened.
    HasMerges,
    /// Files changed since, so what was kept aside cannot be put back.
    NoLongerFits,
    /// Files that exist only here are in the way.
    Overwrite,
    /// A merge, rebase or conflict has to be finished first.
    Unfinished,
    BranchName,
    BranchExists,
    /// The branch here and the request went separate ways.
    BranchDiffers,
    /// The branch has commits that would be lost.
    NotMerged,
    /// The branch is open in another worktree.
    Elsewhere,
    StashConflict,
    /// The changes are back, but what was staged did not fit, so the entry was kept.
    StashStaged,
    StashGone,
    Outdated,
    AlreadyPushed,
    /// The server does not merge or accept the review; the message says why.
    Refused,
    /// The request got new commits after it was opened here.
    HeadMoved,
    /// A file or folder with notes is no longer there.
    FileGone,
    FileExists,
    /// Not every system can store a file with this name.
    FileName,
    /// The file is not UTF-8.
    NotText,
    /// The value is written in a way that is not changed here.
    NotEditable,
    Unauthorized,
    Forbidden,
    NotFound,
    RateLimited,
    Network,
    Keychain,
    Invalid,
    Other,
}

pub type Result<T> = std::result::Result<T, AppError>;

impl AppError {
    pub fn new(kind: Kind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        // reqwest hides the useful part (DNS, certificate) in the source chain.
        let mut message = e.to_string();
        let mut source = std::error::Error::source(&e);
        while let Some(s) = source {
            message.push_str(": ");
            message.push_str(&s.to_string());
            source = s.source();
        }
        Self::new(Kind::Network, message)
    }
}

impl From<keyring::Error> for AppError {
    fn from(e: keyring::Error) -> Self {
        Self::new(Kind::Keychain, e.to_string())
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        Self::new(Kind::Other, e.to_string())
    }
}
