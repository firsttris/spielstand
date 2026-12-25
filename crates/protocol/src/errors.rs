//! What the server answers when it refuses a request. The text is for logs and the command line;
//! the web UI chooses its own words by the code, in the person's language.

use serde::{Deserialize, Serialize};

shared! {
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ErrorBody {
        pub error: String,
        pub code: ErrorCode,
        /// What the refusal is about: a path, or what a program said.
        pub detail: Option<String>,
    }

    /// The names are stable: a page loaded before an update still knows them.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum ErrorCode {
        NotFound,
        /// Not found, and the current state left no such version behind: the server never had it.
        VersionNeverKnown,
        Unauthorized,
        /// Refused for a reason without a code of its own; the text says it.
        BadRequest,
        /// As `BadRequest`, because of the state the server is in.
        Conflict,
        TooManyAttempts,
        /// The body is over the limit of its route.
        TooLarge,
        Internal,
        PasswordTooShort,
        /// Changing it: the current one was not given right.
        PasswordWrong,
        AlreadySetUp,
        /// The head, the open branches or a proposed custom game changed after the web UI showed them.
        StateChanged,
        DeviceOffline,
        /// Another device already has the name.
        DeviceNameTaken,
        /// The game to load a version of runs on that device.
        DevicePlaying,
        KeepBothImpossible,
        GameFolderNotAbsolute,
        ImportFailed,
        /// Neither a folder nor on an rclone remote that is set up.
        ImportSourceUnknown,
        CoversOff,
        CoverKeyMissing,
        CoverKeyMalformed,
        CoverKeyRefused,
        CoverKeyFromEnvironment,
        CoverSourceUnreachable,
        /// Notifications: no address they can be sent to.
        NotifyAddressInvalid,
        /// The first message did not arrive; the detail says why.
        NotifyFailed,
        CustomNoName,
        CustomSwitchName,
        CustomNoPaths,
        CustomTooManyPaths,
        CustomPathTooLong,
        CustomNoAnchor,
        CustomTooBroad,
        CustomParent,
        CustomProtected,
        CustomInstallDir,
    }
}
