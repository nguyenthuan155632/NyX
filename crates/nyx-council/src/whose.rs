//! Who may do what. Said here and nowhere else.

use crate::what::Do;

/// Who may do something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    Person,
    /// The person, and not from a phone.
    Mac,
    Seat,
    SeatOrPerson,
    Nyx,
    /// The person, or NyX where the policy allows it.
    PersonOrNyx,
}

impl Do {
    pub fn whose(&self) -> Whose {
        match self {
            Self::Create(_)
            | Self::Invite { .. }
            | Self::Replace { .. }
            | Self::Detach { .. }
            | Self::Objective { .. }
            | Self::Mode { .. }
            | Self::Pause
            | Self::Resume
            | Self::Freeze { .. }
            | Self::Close { .. }
            | Self::GiveUp { .. }
            | Self::Rule { .. }
            | Self::Later { .. }
            | Self::Confirm { .. }
            | Self::Approve { .. }
            | Self::Whisper { .. }
            | Self::Publish { .. }
            | Self::SwitchSides { .. }
            | Self::ThirdIdea { .. }
            | Self::WantEvidence { .. }
            | Self::Challenge
            | Self::Judge { .. }
            | Self::Fork { .. }
            | Self::Rest { .. }
            | Self::Archive { .. }
            | Self::TakeOver { .. }
            | Self::Mark { .. }
            | Self::Vouch { .. }
            | Self::Land(_)
            | Self::Landed { .. }
            | Self::Drop { .. }
            | Self::Recollect { .. } => Whose::Person,
            // Waking can be taken back from a phone, and not be given there:
            // that is looked at where it is done.
            Self::Wakes { allowed: Some(false), limit: None, seats: None } => Whose::Person,
            Self::Wakes { .. }
            | Self::Policy { .. }
            | Self::NameTarget { .. }
            | Self::ApproveCommit { .. } => Whose::Mac,
            Self::Say(_)
            | Self::Reword { .. }
            | Self::Add(_)
            | Self::Split { .. }
            | Self::ReplaceBy { .. }
            | Self::Link { .. }
            | Self::Reopen { .. }
            | Self::Attach(_)
            | Self::AddTask(_)
            | Self::Area { .. }
            | Self::SetChecks { .. }
            | Self::Draft(_) => Whose::SeatOrPerson,
            Self::Join { .. }
            | Self::Leave
            | Self::Seal { .. }
            | Self::Stand { .. }
            | Self::ChangeContract { .. }
            | Self::Ask { .. }
            | Self::SignExperiment { .. }
            | Self::BeginExperiment { .. }
            | Self::EndExperiment { .. }
            | Self::Take { .. }
            | Self::Progress { .. }
            | Self::Done { .. }
            | Self::Inbox { .. }
            | Self::Ack { .. }
            | Self::Recall { .. } => Whose::Seat,
            Self::Ring { .. }
            | Self::Lost { .. }
            | Self::Returned { .. }
            | Self::Anew { .. }
            | Self::Known { .. }
            | Self::Typed { .. }
            | Self::Interrupt
            | Self::TargetMoved { .. }
            | Self::Stray { .. }
            | Self::Trip { .. }
            | Self::TreeMade { .. }
            | Self::TreeRemoved { .. }
            | Self::JoinEnd { .. }
            | Self::CommitBegin { .. }
            | Self::CommitEnd { .. }
            | Self::CommitSeen { .. }
            | Self::ReviewBegin { .. }
            | Self::ReviewEnd { .. }
            | Self::LandFailed { .. }
            | Self::Kept { .. } => Whose::Nyx,
            Self::AskSealed { .. } | Self::Reveal { .. } | Self::JoinBegin { .. } => {
                Whose::PersonOrNyx
            }
        }
    }

    /// If it binds the seat, or gives away something that is private. Someone
    /// known by its own word only waits for the person then.
    pub fn binds(&self) -> bool {
        !matches!(
            self,
            Self::Say(_)
                | Self::Attach(_)
                | Self::Ask { .. }
                | Self::Inbox { .. }
                | Self::Ack { .. }
                | Self::Join { .. }
                | Self::Recall { .. }
        )
    }

    /// If a subagent may not do it: it has not read what it would sign, and it
    /// does not take the seat of the one that began it. It may look things up,
    /// say them, and attach what it found.
    pub fn needs_the_agent(&self) -> bool {
        self.binds() || matches!(self, Self::Join { .. })
    }
}
