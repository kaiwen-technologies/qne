export const TEXTS = {
  en: {
    title: "Tasks",
    what: "What do you have to do?",
    date: "Date",
    time: "Time of the reminder",
    repeat: "Repeat",
    repeats: {
      none: "Does not repeat",
      daily: "Every day",
      weekdays: "Monday to Friday",
      weekly: "Every week",
      monthly: "Every month",
      yearly: "Every year",
    },
    long: "How long it takes",
    noLength: "No estimate",
    first: "What comes first",
    noFirst: "Waits for no other task",
    /** @param {string} title */
    after: (title) => `After “${title}”`,
    /** @param {string} title
     * @param {number} count */
    free: (title, count) =>
      count === 1 ? `“${title}” no longer waits.` : `${count} tasks no longer wait.`,
    /** @param {string} time
     * @param {boolean} all Whether it is known of all of them. */
    together: (time, all) => `${all ? "about" : "at least"} ${time}`,
    /** @param {string} title
     * @param {string} when */
    take: (title, when) => `Use “${title}”: ${when}`,
    add: "Add",
    save: "Save",
    cancel: "Cancel",
    edit: "Edit",
    remove: "Delete",
    undo: "Undo",
    steps: "Steps",
    /** @param {number} done
     * @param {number} all */
    stepsDone: (done, all) => `Steps: ${done} of ${all} done`,
    newStep: "New step",
    addStep: "Add step",
    editStep: "Change the step",
    up: "Move up",
    groups: { overdue: "Overdue", today: "Today", later: "Later", someday: "Without a date" },
    more: "Show more",
    search: "Search the tasks",
    /** @param {number} open
     * @param {number} done */
    found: (open, done) => (open || done ? `Found: ${open} to do, ${done} done` : "Nothing found."),
    /** @param {number} count
     * @param {boolean} searched */
    notAll: (count, searched) =>
      searched
        ? `Only the last ${count} of them are shown.`
        : `These are the last ${count}. The search looks at all of them.`,
    done: "Done",
    empty: "Nothing to do.",
    /** @param {string} title */
    finished: (title) => `Done: ${title}`,
    /** @param {string} title
     * @param {string} date */
    next: (title, date) => `Done: ${title}. The next time is ${date}.`,
    /** @param {string} title */
    removed: (title) => `Deleted: ${title}`,
    undone: "Undone.",
    oneAtATime: "Save or cancel this one first.",
    needsTitle: "Write what you have to do.",
    needsDate: "A time or a repetition needs a date.",
    reminderFailed: "The task is saved, but Qne cannot remind you of it.",
    loadFailed: "Your tasks could not be read. Close the module and open it again.",
  },
  tr: {
    title: "Görevler",
    what: "Ne yapmanız gerekiyor?",
    date: "Tarih",
    time: "Hatırlatma saati",
    repeat: "Tekrar",
    repeats: {
      none: "Tekrarlanmaz",
      daily: "Her gün",
      weekdays: "Hafta içi her gün",
      weekly: "Her hafta",
      monthly: "Her ay",
      yearly: "Her yıl",
    },
    long: "Ne kadar sürer",
    noLength: "Süre yok",
    first: "Önce bitmesi gereken",
    noFirst: "Başka bir görevi beklemiyor",
    /** @param {string} title */
    after: (title) => `“${title}” bittikten sonra`,
    /** @param {string} title
     * @param {number} count */
    free: (title, count) =>
      count === 1 ? `“${title}” artık beklemiyor.` : `${count} görev artık beklemiyor.`,
    /** @param {string} time
     * @param {boolean} all Whether it is known of all of them. */
    together: (time, all) => `${all ? "yaklaşık" : "en az"} ${time}`,
    /** @param {string} title
     * @param {string} when */
    take: (title, when) => `“${title}” için ${when} kullan`,
    add: "Ekle",
    save: "Kaydet",
    cancel: "Vazgeç",
    edit: "Düzenle",
    remove: "Sil",
    undo: "Geri al",
    steps: "Adımlar",
    /** @param {number} done
     * @param {number} all */
    stepsDone: (done, all) => `Adımlar: ${all} adımdan ${done} tamam`,
    newStep: "Yeni adım",
    addStep: "Adım ekle",
    editStep: "Adımı değiştir",
    up: "Yukarı taşı",
    groups: { overdue: "Gecikmiş", today: "Bugün", later: "Daha sonra", someday: "Tarihsiz" },
    more: "Daha fazla göster",
    search: "Görevlerde ara",
    /** @param {number} open
     * @param {number} done */
    found: (open, done) =>
      open || done ? `Bulunan: ${open} yapılacak, ${done} tamamlanan` : "Sonuç yok.",
    /** @param {number} count
     * @param {boolean} searched */
    notAll: (count, searched) =>
      searched
        ? `Bulunanların yalnızca son ${count} tanesi gösteriliyor.`
        : `Bunlar son ${count} kayıt. Arama hepsine bakar.`,
    done: "Tamamlanan",
    empty: "Yapılacak bir şey yok.",
    /** @param {string} title */
    finished: (title) => `Tamamlandı: ${title}`,
    /** @param {string} title
     * @param {string} date */
    next: (title, date) => `Tamamlandı: ${title}. Bir sonraki tarih: ${date}.`,
    /** @param {string} title */
    removed: (title) => `Silindi: ${title}`,
    undone: "Geri alındı.",
    oneAtATime: "Önce bunu kaydedin ya da vazgeçin.",
    needsTitle: "Ne yapmanız gerektiğini yazın.",
    needsDate: "Saat ya da tekrar için bir tarih gerekir.",
    reminderFailed: "Görev kaydedildi, ama Qne bunu hatırlatamıyor.",
    loadFailed: "Görevleriniz okunamadı. Modülü kapatıp yeniden açın.",
  },
};
