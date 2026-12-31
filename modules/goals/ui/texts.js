export const TEXTS = {
  en: {
    title: "Goals",
    what: "What do you want to reach?",
    target: "How much (if it can be counted)",
    unit: "Of what, such as books",
    until: "Until",
    add: "Add",
    save: "Save",
    cancel: "Cancel",
    edit: "Edit",
    close: "Finish",
    reopen: "Open again",
    remove: "Delete for good",
    empty: "You have no goals yet.",
    needsTitle: "Write what you want to reach.",
    needsNumber: "Write a number above zero, or leave this empty.",
    needsAmount: "Write a number. With a minus it is taken away.",
    needsDate: "This date is not complete.",
    oneAtATime: "Save or cancel this one first.",
    amount: "New progress",
    note: "Add progress",
    /** @param {string} reached
     * @param {string} target
     * @param {string} unit
     * @param {number} percent */
    progress: (reached, target, unit, percent) =>
      `${reached} of ${target}${unit ? ` ${unit}` : ""}, ${percent}%`,
    /** @param {number} days
     * @param {string} date */
    left: (days, date) =>
      days < 0
        ? `ended on ${date}`
        : days === 0
          ? "ends today"
          : `${days} ${days === 1 ? "day" : "days"} left, until ${date}`,
    /** @param {number} number */
    steps: (number) => `What was added (${number})`,
    takeBack: "Remove",
    /** @param {string} title */
    reached: (title) => `Reached: ${title}`,
    /** @param {string} title */
    closed: (title) => `Finished: ${title}`,
    finished: "Finished",
    askTitle: "Delete for good?",
    /** @param {string} title */
    ask: (title) => `“${title}” and its progress cannot be brought back.`,
    /** @param {string} title */
    removed: (title) => `Deleted: ${title}`,
    loadFailed: "Your goals could not be read. Close the module and open it again.",
  },
  tr: {
    title: "Hedefler",
    what: "Neye ulaşmak istiyorsunuz?",
    target: "Ne kadar (sayılabiliyorsa)",
    unit: "Neyden, örneğin kitap",
    until: "Bitiş tarihi",
    add: "Ekle",
    save: "Kaydet",
    cancel: "Vazgeç",
    edit: "Düzenle",
    close: "Tamamla",
    reopen: "Yeniden aç",
    remove: "Kalıcı olarak sil",
    empty: "Henüz hedefiniz yok.",
    needsTitle: "Neye ulaşmak istediğinizi yazın.",
    needsNumber: "Sıfırdan büyük bir sayı yazın ya da burayı boş bırakın.",
    needsAmount: "Bir sayı yazın. Eksiyle yazarsanız düşülür.",
    needsDate: "Bu tarih eksik.",
    oneAtATime: "Önce bunu kaydedin ya da vazgeçin.",
    amount: "Yeni ilerleme",
    note: "İlerleme ekle",
    /** @param {string} reached
     * @param {string} target
     * @param {string} unit
     * @param {number} percent */
    progress: (reached, target, unit, percent) =>
      `${reached} / ${target}${unit ? ` ${unit}` : ""}, %${percent}`,
    /** @param {number} days
     * @param {string} date */
    left: (days, date) =>
      days < 0
        ? `süresi ${date} tarihinde doldu`
        : days === 0
          ? "bugün bitiyor"
          : `${days} gün kaldı, bitiş ${date}`,
    /** @param {number} number */
    steps: (number) => `Eklenenler (${number})`,
    takeBack: "Çıkar",
    /** @param {string} title */
    reached: (title) => `Hedefe ulaşıldı: ${title}`,
    /** @param {string} title */
    closed: (title) => `Tamamlandı: ${title}`,
    finished: "Tamamlananlar",
    askTitle: "Kalıcı olarak silinsin mi?",
    /** @param {string} title */
    ask: (title) => `“${title}” ve ilerlemesi geri getirilemez.`,
    /** @param {string} title */
    removed: (title) => `Silindi: ${title}`,
    loadFailed: "Hedefleriniz okunamadı. Modülü kapatıp yeniden açın.",
  },
};
