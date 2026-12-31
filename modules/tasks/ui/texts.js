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
    add: "Add",
    save: "Save",
    cancel: "Cancel",
    edit: "Edit",
    remove: "Delete",
    undo: "Undo",
    groups: { overdue: "Overdue", today: "Today", later: "Later", someday: "Without a date" },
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
    add: "Ekle",
    save: "Kaydet",
    cancel: "Vazgeç",
    edit: "Düzenle",
    remove: "Sil",
    undo: "Geri al",
    groups: { overdue: "Gecikmiş", today: "Bugün", later: "Daha sonra", someday: "Tarihsiz" },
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
    needsTitle: "Ne yapmanız gerektiğini yazın.",
    needsDate: "Saat ya da tekrar için bir tarih gerekir.",
    reminderFailed: "Görev kaydedildi, ama Qne bunu hatırlatamıyor.",
    loadFailed: "Görevleriniz okunamadı. Modülü kapatıp yeniden açın.",
  },
};
