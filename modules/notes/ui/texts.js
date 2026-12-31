export const TEXTS = {
  en: {
    title: "Notes",
    create: "New note",
    search: "Search notes",
    trash: "Trash",
    back: "Back to the notes",
    empty: "You have no notes yet.",
    nothing: "Nothing found.",
    trashEmpty: "The trash is empty.",
    choose: "Choose a note, or write a new one.",
    noteTitle: "Title",
    text: "Text",
    tags: "Tags, separated by commas",
    pin: "Pin",
    unpin: "Unpin",
    pinned: "Pinned",
    template: "Template",
    makeTemplate: "Use as a template",
    noTemplate: "No longer a template",
    copy: "New note from this",
    more: "Show more",
    /** @param {number} count */
    versions: (count) => `Older versions (${count})`,
    bringBack: "Go back to this",
    versionFailed: "This version could not be read.",
    remove: "Move to trash",
    restore: "Restore",
    forever: "Delete for good",
    emptyTrash: "Empty the trash",
    folder: "Folder",
    allNotes: "All notes",
    noFolder: "Without a folder",
    newFolder: "New folder",
    newInside: "New folder in it",
    inside: "Is in",
    outermost: "No other folder",
    renameFolder: "Rename folder",
    removeFolder: "Delete folder",
    rename: "Rename",
    make: "Create",
    /** @param {string} name */
    folderThere: (name) => `“${name}” is there already.`,
    folderEmpty: "No notes in this folder.",
    /** @param {string} name */
    askFolder: (name) => `Delete the folder “${name}”?`,
    folderMeaning:
      "Its notes stay, without a folder. Folders in it stay as well, with their notes.",
    box: "Add a box to tick",
    list: "To tick",
    /** @param {number} done
     * @param {number} all */
    boxes: (done, all) => `${done} of ${all} done`,
    linkHint: "Write [[title]] to link to another note.",
    /** @param {string} name
     * @param {number} count */
    renew: (name, count) =>
      `${count === 1 ? "1 note links" : `${count} notes link`} to “${name}”. Use the new title there`,
    /** @param {string} names */
    tooLong: (names) => `Not changed, because it would be too long to be saved: ${names}`,
    linksTo: "Links to",
    linkedFrom: "Linked from",
    /** @param {string} name */
    writeLinked: (name) => `${name} (new note)`,
    untitled: "Without a title",
    saving: "Saving…",
    saved: "Saved",
    retry: "Try again",
    removed: "The note is in the trash.",
    restored: "The note is back.",
    deleted: "Deleted for good.",
    cancel: "Cancel",
    askTitle: "Delete for good?",
    askOne: "This note cannot be brought back.",
    /** @param {number} count */
    askAll: (count) =>
      count === 1
        ? "The note in the trash cannot be brought back."
        : `${count} notes in the trash cannot be brought back.`,
    /** @param {number} count */
    count: (count) => (count === 1 ? "1 note" : `${count} notes`),
    loadFailed: "Your notes could not be read. Close the module and open it again.",
  },
  tr: {
    title: "Notlar",
    create: "Yeni not",
    search: "Notlarda ara",
    trash: "Çöp kutusu",
    back: "Notlara dön",
    empty: "Henüz notunuz yok.",
    nothing: "Sonuç yok.",
    trashEmpty: "Çöp kutusu boş.",
    choose: "Bir not seçin ya da yeni bir not yazın.",
    noteTitle: "Başlık",
    text: "Metin",
    tags: "Etiketler, virgülle ayırın",
    pin: "Sabitle",
    unpin: "Sabitlemeyi kaldır",
    pinned: "Sabit",
    template: "Şablon",
    makeTemplate: "Şablon yap",
    noTemplate: "Şablon olmaktan çıkar",
    copy: "Bundan yeni not",
    more: "Daha fazla göster",
    /** @param {number} count */
    versions: (count) => `Önceki sürümler (${count})`,
    bringBack: "Bu sürüme dön",
    versionFailed: "Bu sürüm okunamadı.",
    remove: "Çöpe taşı",
    restore: "Geri getir",
    forever: "Kalıcı olarak sil",
    emptyTrash: "Çöpü boşalt",
    folder: "Klasör",
    allNotes: "Bütün notlar",
    noFolder: "Klasörsüz",
    newFolder: "Yeni klasör",
    newInside: "İçine klasör",
    inside: "Bulunduğu klasör",
    outermost: "Hiçbiri",
    renameFolder: "Klasörü adlandır",
    removeFolder: "Klasörü sil",
    rename: "Adlandır",
    make: "Oluştur",
    /** @param {string} name */
    folderThere: (name) => `“${name}” zaten var.`,
    folderEmpty: "Bu klasörde not yok.",
    /** @param {string} name */
    askFolder: (name) => `“${name}” klasörü silinsin mi?`,
    folderMeaning:
      "İçindeki notlar kalır, yalnızca klasörsüz olur. İçindeki klasörler de notlarıyla birlikte kalır.",
    box: "Onay kutusu ekle",
    list: "İşaretlenecekler",
    /** @param {number} done
     * @param {number} all */
    boxes: (done, all) => `${all} satırdan ${done} tamam`,
    linkHint: "Başka bir nota bağlamak için [[başlık]] yazın.",
    /** @param {string} name
     * @param {number} count */
    renew: (name, count) => `${count} not “${name}” başlığına bağlı. Orada yeni başlığı kullan`,
    /** @param {string} names */
    tooLong: (names) => `Kaydedilemeyecek kadar uzun olacağı için değişmedi: ${names}`,
    linksTo: "Bağlantılar",
    linkedFrom: "Buraya bağlananlar",
    /** @param {string} name */
    writeLinked: (name) => `${name} (yeni not)`,
    untitled: "Başlıksız",
    saving: "Kaydediliyor…",
    saved: "Kaydedildi",
    retry: "Yeniden dene",
    removed: "Not çöp kutusunda.",
    restored: "Not geri geldi.",
    deleted: "Kalıcı olarak silindi.",
    cancel: "Vazgeç",
    askTitle: "Kalıcı olarak silinsin mi?",
    askOne: "Bu not geri getirilemez.",
    /** @param {number} count */
    askAll: (count) => `Çöp kutusundaki ${count} not geri getirilemez.`,
    /** @param {number} count */
    count: (count) => `${count} not`,
    loadFailed: "Notlarınız okunamadı. Modülü kapatıp yeniden açın.",
  },
};
