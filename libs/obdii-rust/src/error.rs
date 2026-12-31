use std::error::Error;
use std::fmt;
use std::io;

/// Every error reported by this library.
///
/// More kinds will come with the client, so a `match` needs a `_` arm.
#[derive(Debug)]
#[non_exhaustive]
pub enum ObdError {
    /// The link to the adapter is gone: Bluetooth dropped, adapter unplugged,
    /// connection closed.
    ConnectionLost {
        /// What the operating system said, if it was an error there.
        cause: Option<io::Error>,
    },
    /// The adapter didn't finish its reply (no `>` prompt) in time.
    Timeout {
        /// The command it was the reply to.
        command: String,
    },
    /// The command can't be sent as it is: it holds a line break, so it would be
    /// more than one command. Nothing was sent.
    InvalidCommand {
        /// The command that was refused.
        command: String,
    },
}

impl ObdError {
    pub(crate) fn closed() -> Self {
        Self::ConnectionLost { cause: None }
    }
}

impl fmt::Display for ObdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // The cause is left to `source`, as error reporters print it too.
            Self::ConnectionLost { .. } => f.write_str("the connection to the adapter was lost"),
            Self::Timeout { command } => write!(f, "no complete reply to {command} in time"),
            Self::InvalidCommand { command } => {
                write!(f, "not one single command: {command:?}")
            }
        }
    }
}

impl Error for ObdError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::ConnectionLost { cause } => cause.as_ref().map(|cause| cause as _),
            _ => None,
        }
    }
}

/// A failed read or write means that the link is gone.
impl From<io::Error> for ObdError {
    fn from(cause: io::Error) -> Self {
        Self::ConnectionLost { cause: Some(cause) }
    }
}
