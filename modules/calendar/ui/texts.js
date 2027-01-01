/** @typedef {import("./events.js").Repeat} Repeat */

/** @param {number} number
 * @param {string} what */
const some = (number, what) => `${number} ${what}${number === 1 ? "" : "s"}`;

export const TEXTS = {
  en: {
    title: "Calendar",
    before: "Earlier month",
    after: "Later month",
    present: "Today",
    view: "Show",
    day: "Day",
    week: "Week",
    add: "New event",
    edit: "Edit",
    editAll: "Edit every time",
    editTitle: "Edit event",
    remove: "Delete",
    skip: "Leave out this day",
    save: "Save",
    cancel: "Cancel",
    /** @param {number} number */
    events: (number) => some(number, "event"),
    nothing: "Nothing is planned.",
    wholeDay: "All day",
    /** @param {string} from
     * @param {string} to */
    between: (from, to) => `${from} to ${to}`,
    fields: {
      title: "What",
      date: "First day",
      time: "From (empty for the whole day)",
      end: "Last day",
      until: "Until",
      place: "Where",
      repeat: "Repeats",
      last: "Repeats until (if it ends)",
      remind: "Reminder",
      text: "Notes",
    },
    repeats: {
      never: "Never",
      daily: "Every day",
      weekdays: "Monday to Friday",
      weekly: "Every week",
      monthly: "Every month",
      yearly: "Every year",
    },
    noReminder: "None",
    /** @param {number} minutes */
    remind: (minutes) =>
      minutes === 0
        ? "When it begins"
        : minutes % 1440 === 0
          ? `${some(minutes / 1440, "day")} before`
          : minutes % 60 === 0
            ? `${some(minutes / 60, "hour")} before`
            : `${minutes} minutes before`,
    remindMeaning: "For an event of a whole day, nine in the morning counts as its beginning.",
    wrong: {
      title: "Write what it is.",
      date: "Write a complete date.",
      end: "The last day cannot be before the first one.",
      long: "This is too long for something that repeats so often.",
      time: "Write from when, or leave both times empty.",
      until: "Write an end that is after the beginning.",
      last: "This cannot be before the first day.",
    },
    removeTitle: "Delete for good?",
    /** @param {string} title */
    removeOne: (title) => `“${title}” goes away and cannot be brought back.`,
    /** @param {string} title */
    removeAll: (title) =>
      `“${title}” goes away with every time that it repeats, also earlier ones.`,
    skipTitle: "Leave out this day?",
    /** @param {string} title
     * @param {string} date */
    skipMeaning: (title, date) => `“${title}” stays, but not on ${date}. This cannot be undone.`,
    reminderFailed: "The event is saved, but Qne cannot remind you of it.",
    import: "Read a file (ICS)",
    export: "For other calendars (ICS)",
    exportTitle: "Events for other calendars",
    exportMeaning: "Copy it with Ctrl+C and save it as a file that ends with .ics.",
    close: "Close",
    importTitle: "Add these events?",
    /** @param {number} added
     * @param {number} replaced */
    found: (added, replaced) =>
      [
        added && `${some(added, "event")} will be added.`,
        replaced && `${some(replaced, "event")} will replace the one that is here from before.`,
      ]
        .filter(Boolean)
        .join(" "),
    /** @param {number} number */
    once: (number) =>
      `${some(number, "event")} repeat${number === 1 ? "s" : ""} in a way that is not known here and will only be there once.`,
    /** @param {number} number */
    guessed: (number) =>
      `The time zone of ${some(number, "event")} is not known, so the time may be wrong.`,
    /** @param {number} number */
    drifting: (number) =>
      `${some(number, "event")} repeat${number === 1 ? "s" : ""} at the time of another place, where the clocks change on other days. For a part of the year the time may be wrong by an hour.`,
    /** @param {number} number */
    gone: (number) =>
      `${some(number, "changed day")} from before ${number === 1 ? "is" : "are"} not in the file any more and will go away.`,
    /** @param {number} number */
    left: (number) => `${some(number, "event")} cannot be read and will be left out.`,
    noReminders: "Reminders are not taken over.",
    /** @param {number} number */
    imported: (number) => `${some(number, "event")} ${number === 1 ? "was" : "were"} stored.`,
    noEvents: "There are no events in this file that can be read.",
    tooLarge: "This file is larger than 5 MB.",
    loadFailed: "Your events could not be read. Close this module and open it again.",
  },
  tr: {
    title: "Takvim",
    before: "Önceki ay",
    after: "Sonraki ay",
    present: "Bugün",
    view: "Göster",
    day: "Gün",
    week: "Hafta",
    add: "Yeni etkinlik",
    edit: "Düzenle",
    editAll: "Hepsini düzenle",
    editTitle: "Etkinliği düzenle",
    remove: "Sil",
    skip: "Yalnızca bu günü çıkar",
    save: "Kaydet",
    cancel: "Vazgeç",
    /** @param {number} number */
    events: (number) => `${number} etkinlik`,
    nothing: "Planlanmış bir şey yok.",
    wholeDay: "Tüm gün",
    /** @param {string} from
     * @param {string} to */
    between: (from, to) => `${from} – ${to}`,
    fields: {
      title: "Ne",
      date: "İlk gün",
      time: "Başlangıç (tüm günse boş)",
      end: "Son gün",
      until: "Bitiş",
      place: "Nerede",
      repeat: "Tekrar",
      last: "Şu güne kadar tekrarla (bitecekse)",
      remind: "Hatırlatma",
      text: "Notlar",
    },
    repeats: {
      never: "Yok",
      daily: "Her gün",
      weekdays: "Pazartesiden cumaya",
      weekly: "Her hafta",
      monthly: "Her ay",
      yearly: "Her yıl",
    },
    noReminder: "Yok",
    /** @param {number} minutes */
    remind: (minutes) =>
      minutes === 0
        ? "Başladığında"
        : minutes % 1440 === 0
          ? `${minutes / 1440} gün önce`
          : minutes % 60 === 0
            ? `${minutes / 60} saat önce`
            : `${minutes} dakika önce`,
    remindMeaning: "Tüm gün süren bir etkinliğin başlangıcı sabah dokuz sayılır.",
    wrong: {
      title: "Ne olduğunu yazın.",
      date: "Tam bir tarih yazın.",
      end: "Son gün, ilk günden önce olamaz.",
      long: "Bu kadar sık tekrarlanan bir şey için bu süre çok uzun.",
      time: "Başlangıç saatini yazın ya da iki saati de boş bırakın.",
      until: "Başlangıçtan sonra olan bir bitiş saati yazın.",
      last: "Bu, ilk günden önce olamaz.",
    },
    removeTitle: "Kalıcı olarak silinsin mi?",
    /** @param {string} title */
    removeOne: (title) => `“${title}” silinir ve geri getirilemez.`,
    /** @param {string} title */
    removeAll: (title) => `“${title}” geçmiştekiler dahil bütün tekrarlarıyla silinir.`,
    skipTitle: "Bu gün çıkarılsın mı?",
    /** @param {string} title
     * @param {string} date */
    skipMeaning: (title, date) => `“${title}” kalır ama ${date} günü olmaz. Bu geri alınamaz.`,
    reminderFailed: "Etkinlik kaydedildi ama Qne onu hatırlatamıyor.",
    import: "Dosyadan al (ICS)",
    export: "Başka takvimler için (ICS)",
    exportTitle: "Başka takvimler için etkinlikler",
    exportMeaning: "Ctrl+C ile kopyalayıp adı .ics ile biten bir dosyaya kaydedin.",
    close: "Kapat",
    importTitle: "Bu etkinlikler eklensin mi?",
    /** @param {number} added
     * @param {number} replaced */
    found: (added, replaced) =>
      [
        added && `${added} etkinlik eklenecek.`,
        replaced && `${replaced} etkinlik, burada önceden olanın yerine geçecek.`,
      ]
        .filter(Boolean)
        .join(" "),
    /** @param {number} number */
    once: (number) =>
      `${number} etkinlik burada bilinmeyen bir biçimde tekrarlanıyor ve yalnızca bir kez görünecek.`,
    /** @param {number} number */
    guessed: (number) => `${number} etkinliğin saat dilimi bilinmiyor, saati yanlış olabilir.`,
    /** @param {number} number */
    drifting: (number) =>
      `${number} etkinlik, saatlerin başka günlerde değiştirildiği bir yerin saatine göre tekrarlanıyor. Yılın bir bölümünde saati bir saat yanlış olabilir.`,
    /** @param {number} number */
    gone: (number) => `Önceden değiştirilmiş ${number} gün artık dosyada yok ve silinecek.`,
    /** @param {number} number */
    left: (number) => `${number} etkinlik okunamıyor ve alınmayacak.`,
    noReminders: "Hatırlatmalar alınmaz.",
    /** @param {number} number */
    imported: (number) => `${number} etkinlik kaydedildi.`,
    noEvents: "Bu dosyada okunabilen bir etkinlik yok.",
    tooLarge: "Bu dosya 5 MB'tan büyük.",
    loadFailed: "Etkinlikleriniz okunamadı. Bu modülü kapatıp yeniden açın.",
  },
};
