export const TEXTS = {
  en: {
    title: "Journal",
    today: "Today",
    earlier: "Month before",
    later: "Month after",
    write: "New entry",
    reading: "Show formatted",
    writing: "Edit the text",
    search: "Search the journal",
    /** @param {number} count */
    found: (count) => (count === 1 ? "1 entry" : `${count} entries`),
    nothing: "Nothing found.",
    more: "Show more",
    empty: "Nothing was written on this day.",
    yearsBefore: "On this day in earlier years",
    ahead: "This day is still to come.",
    text: "Text",
    /** @param {string} time */
    textAt: (time) => `Entry of ${time}`,
    time: "Time",
    mood: "Mood",
    moods: ["Not said", "Bad", "Not so good", "All right", "Good", "Great"],
    delete: "Delete",
    /** @param {string} time */
    deleteAt: (time) => `Delete the entry of ${time}`,
    deleted: "The entry was deleted.",
    photo: "Photo",
    addPhotos: "Add photos",
    /** @param {string} time */
    addPhotosAt: (time) => `Add photos to the entry of ${time}`,
    photoShows: "What the photo shows",
    /** @param {number} number
     * @param {string} time */
    photoShowsAt: (number, time) => `What photo ${number} of ${time} shows`,
    /** @param {number} number
     * @param {string} time */
    deletePhoto: (number, time) => `Delete photo ${number} of ${time}`,
    photoDeleted: "The photo was deleted.",
    photoMissing: "This photo is not there.",
    photosLoading: "The photo is being read…",
    photosFailed: "The photos of this day could not be read. Open the day again.",
    preparing: "Preparing the photos…",
    /** @param {string} names */
    photoFailed: (names) =>
      `These cannot be used: ${names}. Choose pictures of up to 30 MB and 100 megapixels.`,
    /** @param {number} most */
    photosFull: (most) => `An entry has room for ${most} photos.`,
    undo: "Undo",
    saving: "Saving…",
    saved: "Saved",
    retry: "Try again",
    template: "Template",
    templateMeaning: "New entries begin with this text.",
    written: "written",
    loadFailed: "Your journal could not be read. Close the module and open it again.",
  },
  tr: {
    title: "Günlük",
    today: "Bugün",
    earlier: "Önceki ay",
    later: "Sonraki ay",
    write: "Yeni kayıt",
    reading: "Biçimli göster",
    writing: "Metni düzenle",
    search: "Günlükte ara",
    /** @param {number} count */
    found: (count) => `${count} kayıt`,
    nothing: "Sonuç yok.",
    more: "Daha fazla göster",
    empty: "Bu günde kayıt yok.",
    yearsBefore: "Önceki yıllarda bu gün",
    ahead: "Bu gün henüz gelmedi.",
    text: "Metin",
    /** @param {string} time */
    textAt: (time) => `${time} kaydı`,
    time: "Saat",
    mood: "Ruh hali",
    moods: ["Belirtilmedi", "Kötü", "Pek iyi değil", "İdare eder", "İyi", "Harika"],
    delete: "Sil",
    /** @param {string} time */
    deleteAt: (time) => `${time} kaydını sil`,
    deleted: "Kayıt silindi.",
    photo: "Fotoğraf",
    addPhotos: "Fotoğraf ekle",
    /** @param {string} time */
    addPhotosAt: (time) => `${time} kaydına fotoğraf ekle`,
    photoShows: "Fotoğrafta ne var",
    /** @param {number} number
     * @param {string} time */
    photoShowsAt: (number, time) => `${time} kaydının ${number}. fotoğrafında ne var`,
    /** @param {number} number
     * @param {string} time */
    deletePhoto: (number, time) => `${time} kaydının ${number}. fotoğrafını sil`,
    photoDeleted: "Fotoğraf silindi.",
    photoMissing: "Bu fotoğraf yerinde yok.",
    photosLoading: "Fotoğraf okunuyor…",
    photosFailed: "Bu günün fotoğrafları okunamadı. Günü yeniden açın.",
    preparing: "Fotoğraflar hazırlanıyor…",
    /** @param {string} names */
    photoFailed: (names) =>
      `Şunlar kullanılamıyor: ${names}. En fazla 30 MB ve 100 megapiksel olan resimler seçin.`,
    /** @param {number} most */
    photosFull: (most) => `Bir kayıtta en fazla ${most} fotoğrafa yer var.`,
    undo: "Geri al",
    saving: "Kaydediliyor…",
    saved: "Kaydedildi",
    retry: "Yeniden dene",
    template: "Şablon",
    templateMeaning: "Yeni kayıtlar bu metinle başlar.",
    written: "kayıt var",
    loadFailed: "Günlüğünüz okunamadı. Modülü kapatıp yeniden açın.",
  },
};
