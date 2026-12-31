export const TEXTS = {
  en: {
    title: "Habits",
    what: "What do you want to do regularly?",
    goal: "How often",
    /** @param {number} days */
    goals: (days) =>
      days === 7 ? "Every day" : days === 1 ? "Once a week" : `${days} days a week`,
    reminder: "Reminder",
    /** @param {string} time */
    remindsAt: (time) => `reminder at ${time}`,
    reminderFailed: "The habit is saved, but Qne cannot remind you of it.",
    add: "Add",
    save: "Save",
    cancel: "Cancel",
    edit: "Edit",
    archive: "Archive",
    restore: "Restore",
    remove: "Delete for good",
    archived: "Archived",
    empty: "You have no habits yet.",
    needsTitle: "Write what you want to do.",
    needsTime: "Write the whole time, or none.",
    oneAtATime: "Save or cancel this one first.",
    /** @param {number} done
     * @param {number} goal */
    week: (done, goal) => `this week ${done} of ${goal}`,
    /** @param {number} length
     * @param {number} goal */
    streak: (length, goal) => {
      const unit = goal === 7 ? "day" : "week";
      return `${length} ${unit}${length === 1 ? "" : "s"} in a row`;
    },
    /** @param {number} days
     * @param {number} weeks */
    picture: (days, weeks) =>
      `Done on ${days} ${days === 1 ? "day" : "days"} in the last ${weeks} weeks`,
    askTitle: "Delete for good?",
    /** @param {string} title */
    ask: (title) => `“${title}” and all its days cannot be brought back.`,
    /** @param {string} title */
    removed: (title) => `Deleted: ${title}`,
    /** @param {string} title */
    nowArchived: (title) => `Archived: ${title}`,
    loadFailed: "Your habits could not be read. Close the module and open it again.",
  },
  tr: {
    title: "Alışkanlıklar",
    what: "Neyi düzenli yapmak istiyorsunuz?",
    goal: "Ne sıklıkta",
    /** @param {number} days */
    goals: (days) => (days === 7 ? "Her gün" : `Haftada ${days} gün`),
    reminder: "Hatırlatma",
    /** @param {string} time */
    remindsAt: (time) => `hatırlatma ${time}`,
    reminderFailed: "Alışkanlık kaydedildi ama Qne onu hatırlatamıyor.",
    add: "Ekle",
    save: "Kaydet",
    cancel: "Vazgeç",
    edit: "Düzenle",
    archive: "Arşivle",
    restore: "Geri getir",
    remove: "Kalıcı olarak sil",
    archived: "Arşiv",
    empty: "Henüz alışkanlığınız yok.",
    needsTitle: "Ne yapmak istediğinizi yazın.",
    needsTime: "Saati tam yazın ya da boş bırakın.",
    oneAtATime: "Önce bunu kaydedin ya da vazgeçin.",
    /** @param {number} done
     * @param {number} goal */
    week: (done, goal) => `bu hafta ${done}/${goal}`,
    /** @param {number} length
     * @param {number} goal */
    streak: (length, goal) => `üst üste ${length} ${goal === 7 ? "gün" : "hafta"}`,
    /** @param {number} days
     * @param {number} weeks */
    picture: (days, weeks) => `Son ${weeks} haftada ${days} gün yapıldı`,
    askTitle: "Kalıcı olarak silinsin mi?",
    /** @param {string} title */
    ask: (title) => `“${title}” ve bütün günleri geri getirilemez.`,
    /** @param {string} title */
    removed: (title) => `Silindi: ${title}`,
    /** @param {string} title */
    nowArchived: (title) => `Arşivlendi: ${title}`,
    loadFailed: "Alışkanlıklarınız okunamadı. Modülü kapatıp yeniden açın.",
  },
};
