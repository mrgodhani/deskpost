//! Works out which server folder is the archive, the sent folder and so on.

use deskpost_core::model::{FolderRole, MailProvider};

/// A folder on the server. `name` is exactly what the server calls it, still
/// in IMAP's modified UTF-7, because that is what later commands need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteFolder {
    pub name: String,
    pub role: FolderRole,
}

impl RemoteFolder {
    /// The name as a person would read it.
    pub fn display_name(&self) -> String {
        decode_utf7(&self.name)
    }
}

/// True when the provider files a copy of sent mail itself, so the app must
/// not call `append_sent`.
pub fn server_saves_sent_copy(provider: MailProvider) -> bool {
    provider == MailProvider::Gmail
}

/// False when a UID can drop out of a folder's listing although the message
/// still exists. Yahoo and AOL list only the newest messages of a folder, so
/// treating a missing UID as a deletion there would lose old mail.
pub fn vanished_uid_means_deleted(provider: MailProvider) -> bool {
    !matches!(provider, MailProvider::Yahoo | MailProvider::Aol)
}

/// The special-use attributes of one listed folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SpecialUse {
    All,
    Archive,
    Drafts,
    Junk,
    Sent,
    Trash,
    /// A view of messages kept elsewhere, such as starred mail.
    Virtual,
}

#[derive(Debug, Clone)]
pub(crate) struct Listed {
    pub name: String,
    pub delimiter: Option<String>,
    pub special: Option<SpecialUse>,
}

/// Gives each role to at most one folder: by attribute first, then by name,
/// preferring folders near the top of the tree.
pub(crate) fn assign_roles(listed: Vec<Listed>, gmail: bool) -> Vec<RemoteFolder> {
    let mut roles: Vec<FolderRole> = vec![FolderRole::Other; listed.len()];
    let mut taken: Vec<FolderRole> = Vec::new();

    for (index, folder) in listed.iter().enumerate() {
        let role = if folder.name.eq_ignore_ascii_case("INBOX") {
            FolderRole::Inbox
        } else {
            match folder.special {
                Some(SpecialUse::Archive) => FolderRole::Archive,
                Some(SpecialUse::All) if gmail => FolderRole::Archive,
                Some(SpecialUse::Drafts) => FolderRole::Drafts,
                Some(SpecialUse::Junk) => FolderRole::Junk,
                Some(SpecialUse::Sent) => FolderRole::Sent,
                Some(SpecialUse::Trash) => FolderRole::Trash,
                Some(SpecialUse::All | SpecialUse::Virtual) | None => continue,
            }
        };
        if !taken.contains(&role) {
            taken.push(role);
            roles[index] = role;
        }
    }

    for (role, names) in NAMES {
        if taken.contains(role) {
            continue;
        }
        let best = listed
            .iter()
            .enumerate()
            .filter(|(index, folder)| {
                roles[*index] == FolderRole::Other && folder.special.is_none()
            })
            .filter_map(|(index, folder)| {
                let (leaf, depth) = leaf_and_depth(folder);
                let rank = names.iter().position(|name| *name == leaf)?;
                Some((depth, rank, index))
            })
            .min();
        if let Some((_, _, index)) = best {
            roles[index] = *role;
        }
    }

    listed
        .into_iter()
        .zip(roles)
        .map(|(folder, role)| RemoteFolder {
            name: folder.name,
            role,
        })
        .collect()
}

fn leaf_and_depth(folder: &Listed) -> (String, usize) {
    let decoded = decode_utf7(&folder.name).to_lowercase();
    let Some(delimiter) = folder.delimiter.as_deref().filter(|d| !d.is_empty()) else {
        return (decoded.trim().to_owned(), 0);
    };
    let path: Vec<&str> = decoded.split(delimiter).collect();
    // Many servers keep every folder under INBOX; that is still the top level.
    let depth = path.len() - 1 - usize::from(path.len() > 1 && path[0] == "inbox");
    (
        path.last().copied().unwrap_or_default().trim().to_owned(),
        depth,
    )
}

/// The name for a folder the server lacks, placed where its siblings are.
pub(crate) fn name_for_new(role: FolderRole, folders: &[RemoteFolder]) -> Option<String> {
    let name = match role {
        FolderRole::Archive => "Archive",
        FolderRole::Trash => "Trash",
        FolderRole::Junk => "Junk",
        _ => return None,
    };
    let siblings: Vec<&str> = folders
        .iter()
        .filter(|folder| folder.role != FolderRole::Inbox)
        .map(|folder| folder.name.as_str())
        .collect();
    let prefix = ["INBOX.", "INBOX/"].into_iter().find(|prefix| {
        !siblings.is_empty() && siblings.iter().all(|name| name.starts_with(prefix))
    });
    Some(format!("{}{name}", prefix.unwrap_or_default()))
}

/// Decodes IMAP's modified UTF-7 (RFC 3501, section 5.1.3). Text that is not
/// valid is kept as it is, since some servers send plain UTF-8.
pub(crate) fn decode_utf7(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('-') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let encoded = &after[..end];
        if encoded.is_empty() {
            out.push('&');
        } else if let Some(text) = decode_utf16_base64(encoded) {
            out.push_str(&text);
        } else {
            out.push_str(&rest[start..start + end + 2]);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn decode_utf16_base64(encoded: &str) -> Option<String> {
    use base64::Engine as _;
    use base64::alphabet::IMAP_MUTF7;
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

    const ENGINE: GeneralPurpose = GeneralPurpose::new(
        &IMAP_MUTF7,
        GeneralPurposeConfig::new()
            .with_decode_allow_trailing_bits(true)
            .with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let bytes = ENGINE.decode(encoded).ok()?;
    let (pairs, []) = bytes.as_chunks::<2>() else {
        return None;
    };
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
    String::from_utf16(&units).ok()
}

/// Names servers and mail apps give these folders, most likely first.
const NAMES: &[(FolderRole, &[&str])] = &[
    (
        FolderRole::Sent,
        &[
            "sent",
            "sent items",
            "sent mail",
            "sent messages",
            "sent-mail",
            "gesendet",
            "gesendete elemente",
            "gesendete objekte",
            "gesendete",
            "envoyés",
            "éléments envoyés",
            "messages envoyés",
            "courrier envoyé",
            "enviados",
            "elementos enviados",
            "correo enviado",
            "mensajes enviados",
            "itens enviados",
            "mensagens enviadas",
            "e-mails enviados",
            "posta inviata",
            "inviata",
            "inviati",
            "elementi inviati",
            "verzonden",
            "verzonden items",
            "verzonden berichten",
            "skickat",
            "skickade",
            "skickade objekt",
            "sendt",
            "sendt post",
            "sendte elementer",
            "lähetetyt",
            "lähetetyt viestit",
            "wysłane",
            "elementy wysłane",
            "odeslané",
            "odeslaná pošta",
            "gönderilmiş öğeler",
            "gönderilmiş postalar",
            "gönderilenler",
            "отправленные",
            "надіслані",
            "elküldött elemek",
            "elküldött üzenetek",
            "trimise",
            "elemente trimise",
            "απεσταλμένα",
            "送信済み",
            "送信済みアイテム",
            "送信済みメール",
            "已发送",
            "已发送邮件",
            "寄件備份",
            "보낸 편지함",
            "보낸편지함",
        ],
    ),
    (
        FolderRole::Drafts,
        &[
            "drafts",
            "draft",
            "entwürfe",
            "entwurf",
            "brouillons",
            "brouillon",
            "borradores",
            "borrador",
            "rascunhos",
            "bozze",
            "concepten",
            "utkast",
            "kladder",
            "luonnokset",
            "szkice",
            "wersje robocze",
            "koncepty",
            "taslaklar",
            "черновики",
            "чернетки",
            "piszkozatok",
            "schițe",
            "ciorne",
            "πρόχειρα",
            "下書き",
            "草稿",
            "草稿箱",
            "임시 보관함",
            "임시보관함",
        ],
    ),
    (
        FolderRole::Trash,
        &[
            "trash",
            "deleted items",
            "deleted messages",
            "deleted",
            "bin",
            "wastebasket",
            "papierkorb",
            "gelöschte elemente",
            "gelöschte objekte",
            "gelöscht",
            "corbeille",
            "éléments supprimés",
            "messages supprimés",
            "supprimés",
            "papelera",
            "papelera de reciclaje",
            "elementos eliminados",
            "eliminados",
            "lixo",
            "lixeira",
            "itens excluídos",
            "itens eliminados",
            "cestino",
            "posta eliminata",
            "elementi eliminati",
            "prullenbak",
            "verwijderde items",
            "verwijderde berichten",
            "papperskorgen",
            "borttaget",
            "borttagna objekt",
            "papirkurv",
            "slettet post",
            "slettede elementer",
            "roskakori",
            "poistetut",
            "kosz",
            "elementy usunięte",
            "koš",
            "odstraněná pošta",
            "çöp kutusu",
            "çöp",
            "silinmiş öğeler",
            "корзина",
            "удаленные",
            "удалённые",
            "кошик",
            "видалені",
            "kuka",
            "törölt elemek",
            "coș de gunoi",
            "elemente șterse",
            "κάδος απορριμμάτων",
            "διαγραμμένα",
            "ごみ箱",
            "ゴミ箱",
            "削除済みアイテム",
            "已删除邮件",
            "已删除",
            "垃圾桶",
            "휴지통",
            "지운 편지함",
        ],
    ),
    (
        FolderRole::Junk,
        &[
            "junk",
            "spam",
            "junk e-mail",
            "junk email",
            "junk mail",
            "bulk mail",
            "bulk",
            "unerwünscht",
            "spamverdacht",
            "junk-e-mail",
            "courrier indésirable",
            "indésirables",
            "pourriel",
            "correo no deseado",
            "no deseado",
            "lixo eletrônico",
            "lixo eletrónico",
            "posta indesiderata",
            "ongewenste e-mail",
            "ongewenst",
            "skräppost",
            "søppelpost",
            "uønsket e-mail",
            "uønsket post",
            "roskaposti",
            "wiadomości-śmieci",
            "wiadomości śmieci",
            "nevyžádaná pošta",
            "önemsiz",
            "önemsiz e-posta",
            "gereksiz",
            "спам",
            "нежелательная почта",
            "небажана пошта",
            "levélszemét",
            "e-mail nedorit",
            "ανεπιθύμητη αλληλογραφία",
            "迷惑メール",
            "垃圾邮件",
            "垃圾郵件",
            "스팸 메일함",
            "스팸메일함",
            "정크 메일",
        ],
    ),
    (
        FolderRole::Archive,
        &[
            "archive",
            "archives",
            "archived",
            "archiv",
            "archivo",
            "archivados",
            "arquivo",
            "arquivo morto",
            "arquivados",
            "archivio",
            "archief",
            "arkiv",
            "arkisto",
            "archiwum",
            "arşiv",
            "архив",
            "архів",
            "archívum",
            "arhivă",
            "αρχειοθήκη",
            "アーカイブ",
            "存档",
            "归档",
            "封存",
            "보관함",
            "보관 처리",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(name: &str, special: Option<SpecialUse>) -> Listed {
        Listed {
            name: name.into(),
            delimiter: Some("/".into()),
            special,
        }
    }

    fn role_of(folders: &[RemoteFolder], name: &str) -> FolderRole {
        folders
            .iter()
            .find(|folder| folder.name == name)
            .map(|folder| folder.role)
            .expect("folder")
    }

    #[test]
    fn attributes_win_over_names() {
        let folders = assign_roles(
            vec![
                listed("inbox", None),
                listed("Sent", None),
                listed("Outgoing", Some(SpecialUse::Sent)),
                listed("Starred", Some(SpecialUse::Virtual)),
            ],
            false,
        );
        assert_eq!(role_of(&folders, "inbox"), FolderRole::Inbox);
        assert_eq!(role_of(&folders, "Outgoing"), FolderRole::Sent);
        assert_eq!(role_of(&folders, "Sent"), FolderRole::Other);
        assert_eq!(role_of(&folders, "Starred"), FolderRole::Other);
    }

    #[test]
    fn all_mail_is_the_archive_only_on_gmail() {
        let list = || {
            vec![
                listed("[Gmail]/Alle Nachrichten", Some(SpecialUse::All)),
                listed("[Gmail]/Papierkorb", Some(SpecialUse::Trash)),
            ]
        };
        let gmail = assign_roles(list(), true);
        assert_eq!(gmail[0].role, FolderRole::Archive);
        assert_eq!(gmail[1].role, FolderRole::Trash);
        assert_eq!(assign_roles(list(), false)[0].role, FolderRole::Other);
    }

    #[test]
    fn localised_names_work_without_attributes() {
        let folders = assign_roles(
            vec![
                listed("INBOX", None),
                listed("Gesendete Elemente", None),
                listed("Entw&APw-rfe", None),
                listed("Gel&APY-schte Elemente", None),
                listed("Junk-E-Mail", None),
                listed("Archiv", None),
                listed("&ZeVnLIqe-", None),
            ],
            false,
        );
        let roles: Vec<_> = folders.iter().map(|folder| folder.role).collect();
        assert_eq!(
            roles,
            [
                FolderRole::Inbox,
                FolderRole::Sent,
                FolderRole::Drafts,
                FolderRole::Trash,
                FolderRole::Junk,
                FolderRole::Archive,
                FolderRole::Other
            ]
        );
        assert_eq!(folders[6].display_name(), "日本語");
        assert_eq!(folders[2].display_name(), "Entwürfe");
    }

    #[test]
    fn a_top_level_folder_beats_a_nested_namesake() {
        let folders = assign_roles(
            vec![
                listed("Projects/Archive", None),
                listed("INBOX/Archive", None),
                listed("Clients/Sent", None),
            ],
            false,
        );
        assert_eq!(role_of(&folders, "INBOX/Archive"), FolderRole::Archive);
        assert_eq!(role_of(&folders, "Projects/Archive"), FolderRole::Other);
        assert_eq!(role_of(&folders, "Clients/Sent"), FolderRole::Sent);
    }

    #[test]
    fn each_role_is_given_once() {
        let folders = assign_roles(
            vec![
                listed("Trash", Some(SpecialUse::Trash)),
                listed("Deleted Items", Some(SpecialUse::Trash)),
                listed("Bin", None),
            ],
            false,
        );
        let trash = folders.iter().filter(|f| f.role == FolderRole::Trash);
        assert_eq!(trash.count(), 1);
        assert_eq!(folders[0].role, FolderRole::Trash);
    }

    #[test]
    fn utf7_survives_bad_input() {
        assert_eq!(decode_utf7("R&-D"), "R&D");
        assert_eq!(decode_utf7("&2D3eAA-"), "\u{1f600}");
        for odd in ["&", "&abc", "&!!!-", "Caf\u{e9}", "&AA-", "&2D0-"] {
            assert_eq!(decode_utf7(odd), odd, "{odd}");
        }
    }

    #[test]
    fn new_folders_follow_the_servers_layout() {
        let folder = |name: &str, role| RemoteFolder {
            name: name.into(),
            role,
        };
        let nested = [
            folder("INBOX", FolderRole::Inbox),
            folder("INBOX.Sent", FolderRole::Sent),
        ];
        assert_eq!(
            name_for_new(FolderRole::Archive, &nested).as_deref(),
            Some("INBOX.Archive")
        );
        let flat = [
            folder("INBOX", FolderRole::Inbox),
            folder("Sent", FolderRole::Sent),
        ];
        assert_eq!(
            name_for_new(FolderRole::Trash, &flat).as_deref(),
            Some("Trash")
        );
        assert_eq!(name_for_new(FolderRole::Sent, &flat), None);
        assert_eq!(name_for_new(FolderRole::Junk, &[]).as_deref(), Some("Junk"));
    }

    #[test]
    fn provider_quirks() {
        assert!(server_saves_sent_copy(MailProvider::Gmail));
        assert!(!server_saves_sent_copy(MailProvider::Fastmail));
        assert!(!vanished_uid_means_deleted(MailProvider::Yahoo));
        assert!(vanished_uid_means_deleted(MailProvider::Gmail));
    }
}
