/** @param {number} minutes
 * @param {string} hour
 * @param {string} minute */
const time = (minutes, hour, minute) =>
  [
    minutes >= 60 && `${Math.floor(minutes / 60)} ${hour}`,
    (minutes % 60 || !minutes) && `${minutes % 60} ${minute}`,
  ]
    .filter(Boolean)
    .join(" ");

export const TEXTS = {
  en: {
    title: "Focus",
    what: "What do you want to work on?",
    kinds: { focus: "Work", short: "Short break", long: "Long break" },
    start: { focus: "Start working", short: "Start the short break", long: "Start the long break" },
    pause: "Pause",
    goOn: "Continue",
    stop: "Stop",
    paused: "Paused",
    over: {
      focus: "The time to work is over.",
      short: "The break is over.",
      long: "The break is over.",
    },
    /** @param {string} minutes */
    kept: (minutes) => `Stopped. ${minutes} of work were kept.`,
    stopped: "Stopped.",
    lengths: "Lengths in minutes",
    today: "Today",
    nothing: "You have not worked with it today.",
    noName: "Without a name",
    week: "The last seven days",
    remove: "Delete",
    /** @param {string} what
     * @param {string} at */
    removeOne: (what, at) => `Delete: ${what}, ${at}`,
    askTitle: "Delete this time?",
    /** @param {string} what */
    ask: (what) => `“${what}” no longer counts afterwards. This cannot be undone.`,
    cancel: "Cancel",
    /** @param {number} minutes */
    time: (minutes) => time(minutes, "h", "min"),
    notToldLater: "Qne cannot tell you when the time is over. Keep this page open.",
    loadFailed: "Your times could not be read. Close the module and open it again.",
  },
  tr: {
    title: "Odak",
    what: "Ne üzerinde çalışacaksınız?",
    kinds: { focus: "Çalışma", short: "Kısa mola", long: "Uzun mola" },
    start: { focus: "Çalışmaya başla", short: "Kısa molayı başlat", long: "Uzun molayı başlat" },
    pause: "Duraklat",
    goOn: "Devam et",
    stop: "Bitir",
    paused: "Duraklatıldı",
    over: { focus: "Çalışma süresi bitti.", short: "Mola bitti.", long: "Mola bitti." },
    /** @param {string} minutes */
    kept: (minutes) => `Bitirildi. ${minutes} çalışma kaydedildi.`,
    stopped: "Bitirildi.",
    lengths: "Süreler (dakika)",
    today: "Bugün",
    nothing: "Bugün henüz çalışma kaydınız yok.",
    noName: "Adsız",
    week: "Son yedi gün",
    remove: "Sil",
    /** @param {string} what
     * @param {string} at */
    removeOne: (what, at) => `Sil: ${what}, ${at}`,
    askTitle: "Bu süre silinsin mi?",
    /** @param {string} what */
    ask: (what) => `“${what}” artık sayılmaz. Bu geri alınamaz.`,
    cancel: "Vazgeç",
    /** @param {number} minutes */
    time: (minutes) => time(minutes, "sa", "dk"),
    notToldLater: "Qne süre bitince haber veremeyecek. Bu sayfayı açık tutun.",
    loadFailed: "Süreleriniz okunamadı. Modülü kapatıp yeniden açın.",
  },
};
