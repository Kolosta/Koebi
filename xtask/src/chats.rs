//! Which AI chat works where on this computer: on which issues, and in which folder.
//!
//! GitHub knows people, not their chats: two chats of the same person would take the same issue,
//! or edit the same folder. Each chat keeps a small file in the `.git` directory, which the
//! worktrees of a clone share and which is never pushed. The hook
//! `.claude/hooks/guard-folder.sh` reads and writes the same files before an edit.

use std::fs::{self, File};
use std::path::PathBuf;
use std::process::Command;

use crate::util::{Result, git};

/// The folder of the chats' files, in the `.git` directory.
const FOLDER: &str = "koebi-chats";

/// What a chat works on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Chat {
    id: String,
    /// The process of the chat: it stays the same when the user clears the conversation.
    process: String,
    pub(crate) folder: String,
    pub(crate) issues: Vec<u32>,
}

impl Chat {
    fn parse(id: &str, text: &str) -> Self {
        let field = |name: &str| {
            let mut lines = text.lines().filter_map(|line| line.split_once(' '));
            lines.find(|(key, _)| *key == name).map(|(_, value)| value)
        };
        let numbers = field("issues").unwrap_or_default().split(' ');
        Self {
            id: id.to_owned(),
            process: field("process").unwrap_or_default().to_owned(),
            folder: field("folder").unwrap_or_default().to_owned(),
            issues: numbers.filter_map(|number| number.parse().ok()).collect(),
        }
    }

    fn render(&self) -> String {
        let issues: Vec<_> = self.issues.iter().map(u32::to_string).collect();
        format!(
            "process {}\nfolder {}\nissues {}\n",
            self.process,
            self.folder,
            issues.join(" ")
        )
    }

    /// Whether the chat's program still runs. Without its number, it is taken to.
    fn is_open(&self) -> bool {
        let Ok(process) = self.process.parse::<u32>() else {
            return true;
        };
        let listed = if cfg!(windows) {
            let filter = format!("PID eq {process}");
            Command::new("tasklist")
                .args(["/FI", &filter, "/NH"])
                .output()
        } else {
            let process = process.to_string();
            Command::new("ps")
                .args(["-p", &process, "-o", "pid="])
                .output()
        };
        // A number is given again to other programs: on Windows, the name tells them apart.
        listed.is_ok_and(|output| {
            let text = String::from_utf8_lossy(&output.stdout).to_lowercase();
            if cfg!(windows) {
                text.contains("claude") || text.contains("node")
            } else {
                !text.trim().is_empty()
            }
        })
    }

    /// Why someone else may not work in the folder of this chat yet, if so.
    fn keeps_folder(
        &self,
        is_open: bool,
        has_changes: bool,
        asked: &[u32],
        is_issue_open: impl Fn(u32) -> bool,
    ) -> Option<String> {
        let issues: Vec<_> = self.issues.iter().map(|n| format!("#{n}")).collect();
        let on = if issues.is_empty() {
            String::new()
        } else {
            format!(" on {}", issues.join(", "))
        };
        if is_open && (has_changes || self.issues.iter().any(|n| is_issue_open(*n))) {
            return Some(format!("another chat works{on} in this folder"));
        }
        let goes_on = self.issues.iter().any(|number| asked.contains(number));
        if !is_open && has_changes && !goes_on {
            return Some(format!(
                "this folder has uncommitted changes, perhaps of a closed chat that worked{on}"
            ));
        }
        None
    }
}

/// The chats of this computer that work on this clone.
#[derive(Debug)]
pub(crate) struct Chats {
    dir: PathBuf,
    /// This chat; `None` in a terminal.
    own: Option<Chat>,
    /// The others, and whether they are still open.
    others: Vec<(Chat, bool)>,
    /// What this chat was before the user cleared its conversation.
    former: Vec<String>,
}

impl Chats {
    fn dir() -> Result<PathBuf> {
        let git_dir = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
        Ok(PathBuf::from(git_dir).join(FOLDER))
    }

    /// Lets one claim at a time read and write the chats' files, until the lock is dropped.
    pub(crate) fn lock() -> Result<File> {
        let dir = Self::dir()?;
        fs::create_dir_all(&dir)?;
        let file = File::create(dir.join(".lock"))?;
        file.lock()?;
        Ok(file)
    }

    pub(crate) fn read() -> Result<Self> {
        let dir = Self::dir()?;
        let folder = git(&["rev-parse", "--show-toplevel"])?;
        let variable = |name: &str| std::env::var(name).unwrap_or_default();
        let id = variable("CLAUDE_CODE_SESSION_ID");
        let process = variable("CLAUDE_PID");
        let mut own = (!id.is_empty()).then(|| Chat {
            id,
            process,
            folder,
            issues: Vec::new(),
        });
        let mut others = Vec::new();
        let mut former = Vec::new();
        for entry in fs::read_dir(&dir).into_iter().flatten() {
            let path = entry?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            let chat = Chat::parse(&name, &fs::read_to_string(&path)?);
            match &mut own {
                Some(own) if own.id == chat.id => own.issues = chat.issues,
                Some(own) if !own.process.is_empty() && own.process == chat.process => {
                    former.push(chat.id);
                }
                _ => {
                    let is_open = chat.is_open();
                    others.push((chat, is_open));
                }
            }
        }
        Ok(Self {
            dir,
            own,
            others,
            former,
        })
    }

    /// The open chat, other than this one, that works on an issue.
    pub(crate) fn on_issue(&self, number: u32) -> Option<&Chat> {
        let mut open = self.others.iter().filter(|(_, is_open)| *is_open);
        open.find(|(chat, _)| chat.issues.contains(&number))
            .map(|(chat, _)| chat)
    }

    /// Notes that this chat works on `asked` in the current folder, and that chats that are done
    /// with the folder no longer do. Refuses when one is not, unless `force`. Returns the issues it
    /// did not work on before.
    pub(crate) fn enter(
        &mut self,
        asked: &[u32],
        force: bool,
        is_issue_open: impl Fn(u32) -> bool,
    ) -> Result<Vec<u32>> {
        let Some(own) = &mut self.own else {
            return Ok(Vec::new());
        };
        let has_changes = !git(&["status", "--porcelain"])?.is_empty();
        let here = |chat: &Chat| chat.folder == own.folder;
        if !force {
            for (chat, is_open) in self.others.iter().filter(|(chat, _)| here(chat)) {
                if let Some(why) = chat.keeps_folder(*is_open, has_changes, asked, &is_issue_open) {
                    return Err(format!(
                        "{why} ({}): nothing was claimed.\nWork in another folder (`git worktree \
                         add`), wait for it to end, or take the folder over, before any issue: cargo \
                         xtask claim --force",
                        own.folder
                    )
                    .into());
                }
            }
        }
        let done = self.others.iter().filter(|(chat, _)| here(chat));
        for id in done.map(|(chat, _)| &chat.id).chain(&self.former) {
            fs::remove_file(self.dir.join(id))?;
        }
        own.issues.retain(|number| is_issue_open(*number));
        let mut added = asked.to_vec();
        added.retain(|number| !own.issues.contains(number));
        own.issues.extend(&added);
        own.issues.sort_unstable();
        own.issues.dedup();
        fs::write(self.dir.join(&own.id), own.render())?;
        Ok(added)
    }

    /// Notes that this chat works on nothing any more.
    pub(crate) fn leave(&self) -> Result<()> {
        if let Some(own) = &self.own {
            let file = self.dir.join(&own.id);
            if file.exists() {
                fs::remove_file(file)?;
            }
        }
        Ok(())
    }

    /// Notes that this chat does not work on these issues after all.
    pub(crate) fn drop_issues(&mut self, numbers: &[u32]) -> Result<()> {
        if let Some(own) = &mut self.own {
            own.issues.retain(|number| !numbers.contains(number));
            fs::write(self.dir.join(&own.id), own.render())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(issues: &[u32]) -> Chat {
        Chat {
            id: "a1".into(),
            process: "42".into(),
            folder: "D:/with a space/koebi".into(),
            issues: issues.to_vec(),
        }
    }

    #[test]
    fn a_chat_reads_back_what_it_wrote() {
        for issues in [&[][..], &[459, 460]] {
            let chat = chat(issues);
            assert_eq!(Chat::parse("a1", &chat.render()), chat);
        }
        assert_eq!(Chat::parse("a1", "").issues, []);
    }

    #[test]
    fn a_folder_is_kept_while_its_chat_is_not_done() {
        let kept = |issues: &[u32], is_open, has_changes, asked: &[u32]| {
            let is_issue_open = |number| number < 100;
            let why = chat(issues).keeps_folder(is_open, has_changes, asked, is_issue_open);
            why.is_some()
        };
        // An open chat, on an open issue or with uncommitted work.
        assert!(kept(&[1], true, false, &[2]) && kept(&[], true, true, &[2]));
        // Done: its issues are closed, and nothing is left to commit.
        assert!(!kept(&[100], true, false, &[2]) && !kept(&[], true, false, &[2]));
        // Closed: only what it did not commit counts, unless its issue goes on.
        assert!(!kept(&[1], false, false, &[2]));
        assert!(kept(&[1], false, true, &[2]) && !kept(&[1], false, true, &[1]));
    }

    #[test]
    fn a_program_that_ended_is_not_open() {
        let mut ended = chat(&[]);
        ended.process = u32::MAX.to_string();
        assert!(!ended.is_open());
        ended.process.clear();
        assert!(ended.is_open());
    }
}
