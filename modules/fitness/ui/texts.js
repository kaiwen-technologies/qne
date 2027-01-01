/** @param {number} number
 * @param {string} what */
const some = (number, what) => `${number} ${what}${number === 1 ? "" : "s"}`;

export const TEXTS = {
  en: {
    title: "Fitness",
    /** @param {number} number */
    week: (number) =>
      number ? `${some(number, "workout")} this week` : "No workout this week yet",
    programs: "Programs",
    noPrograms: "You have no programs yet. A program is a list of exercises for a workout.",
    newProgram: "New program",
    editProgram: "Edit program",
    start: "Start",
    free: "Start without a program",
    edit: "Edit",
    remove: "Delete",
    save: "Save",
    cancel: "Cancel",
    name: "Name of the program",
    exercise: "Exercise",
    sets: "Sets",
    reps: "Repetitions",
    weight: "Weight (kg)",
    addExercise: "Add exercise",
    removeExercise: "Remove",
    up: "Move up",
    /** @param {string} exercise
     * @param {number} set */
    set: (exercise, set) => `${exercise}, set ${set}`,
    done: "Done",
    addSet: "Add a set",
    removeSet: "Remove the last set",
    unnamed: "Workout",
    /** @param {string} time */
    begun: (time) => `Begun at ${time}`,
    /** @param {number} done
     * @param {number} all */
    ticked: (done, all) => `${done} of ${some(all, "set")} done`,
    /** @param {string} sets */
    last: (sets) => `Last time: ${sets}`,
    emptyWorkout: "Add the first exercise.",
    finish: "Finish workout",
    discard: "Discard",
    /** @param {number} sets */
    openSets: (sets) =>
      `${some(sets, "set")} ${sets === 1 ? "is" : "are"} not ticked and will not be kept.`,
    openTitle: "Finish the workout?",
    discardTitle: "Discard this workout?",
    discardMeaning: "Nothing of it will be kept.",
    dropTitle: "Remove this exercise?",
    /** @param {string} name */
    dropMeaning: (name) => `The sets of “${name}” that you ticked go away with it.`,
    /** @param {string} title */
    finished: (title) => `“${title}” is kept.`,
    progress: "Progress",
    /** @param {string} set
     * @param {string} date */
    best: (set, date) => `Best set: ${set}, on ${date}`,
    /** @param {number} number */
    newest: (number) => `The best set of each of the last ${some(number, "workout")} with it:`,
    history: "Workouts",
    noHistory: "Workouts that you finish are listed here.",
    /** @param {number} number */
    minutes: (number) => `${number} min`,
    /** @param {number} number */
    setCount: (number) => some(number, "set"),
    /** @param {number} number */
    exerciseCount: (number) => some(number, "exercise"),
    /** @param {number} number
     * @param {string | undefined} weight */
    times: (number, weight) => (weight ? `${number} × ${weight} kg` : some(number, "repetition")),
    /** @param {string} weight */
    lifted: (weight) => `${weight} kg in total`,
    again: "Do it again",
    more: "Show more",
    removeTitle: "Delete for good?",
    /** @param {string} name */
    removeProgram: (name) => `“${name}” goes away. The workouts that you did with it stay.`,
    /** @param {string} name
     * @param {string} date */
    removeWorkout: (name, date) =>
      `“${name}” of ${date} goes away, also from your progress. It cannot be brought back.`,
    /** @param {string} name */
    removed: (name) => `“${name}” was deleted.`,
    needs: {
      title: "Give the program a name.",
      name: "Write which exercise it is.",
      sets: "Write a whole number of sets from 1 to 30.",
      reps: "Write a whole number of repetitions from 1 to 9999.",
      weight: "Write a weight up to 9999, or leave it empty.",
      exercise: "Add at least one exercise.",
      ticked: "Tick at least one set, or discard the workout.",
    },
    full: "There is only room for 30.",
    loadFailed: "Your workouts could not be read. Close this module and open it again.",
  },
  tr: {
    title: "Fitness",
    /** @param {number} number */
    week: (number) => (number ? `Bu hafta ${number} antrenman` : "Bu hafta henüz antrenman yok"),
    programs: "Programlar",
    noPrograms: "Henüz programınız yok. Program, bir antrenmandaki egzersizlerin listesidir.",
    newProgram: "Yeni program",
    editProgram: "Programı düzenle",
    start: "Başla",
    free: "Programsız başla",
    edit: "Düzenle",
    remove: "Sil",
    save: "Kaydet",
    cancel: "Vazgeç",
    name: "Programın adı",
    exercise: "Egzersiz",
    sets: "Set",
    reps: "Tekrar",
    weight: "Ağırlık (kg)",
    addExercise: "Egzersiz ekle",
    removeExercise: "Kaldır",
    up: "Yukarı taşı",
    /** @param {string} exercise
     * @param {number} set */
    set: (exercise, set) => `${exercise}, ${set}. set`,
    done: "Yapıldı",
    addSet: "Set ekle",
    removeSet: "Son seti kaldır",
    unnamed: "Antrenman",
    /** @param {string} time */
    begun: (time) => `Başlangıç: ${time}`,
    /** @param {number} done
     * @param {number} all */
    ticked: (done, all) => `${all} setten ${done} tamam`,
    /** @param {string} sets */
    last: (sets) => `Geçen sefer: ${sets}`,
    emptyWorkout: "İlk egzersizi ekleyin.",
    finish: "Antrenmanı bitir",
    discard: "Sil ve çık",
    /** @param {number} sets */
    openSets: (sets) => `${sets} set işaretlenmedi ve saklanmayacak.`,
    openTitle: "Antrenman bitirilsin mi?",
    discardTitle: "Bu antrenman silinsin mi?",
    discardMeaning: "Hiçbir şeyi saklanmayacak.",
    dropTitle: "Bu egzersiz kaldırılsın mı?",
    /** @param {string} name */
    dropMeaning: (name) => `“${name}” için işaretlediğiniz setler de gider.`,
    /** @param {string} title */
    finished: (title) => `“${title}” saklandı.`,
    progress: "İlerleme",
    /** @param {string} set
     * @param {string} date */
    best: (set, date) => `En iyi set: ${set}, ${date}`,
    /** @param {number} number */
    newest: (number) => `Bu egzersizin olduğu son ${number} antrenmanın en iyi setleri:`,
    history: "Antrenmanlar",
    noHistory: "Bitirdiğiniz antrenmanlar burada listelenir.",
    /** @param {number} number */
    minutes: (number) => `${number} dk`,
    /** @param {number} number */
    setCount: (number) => `${number} set`,
    /** @param {number} number */
    exerciseCount: (number) => `${number} egzersiz`,
    /** @param {number} number
     * @param {string | undefined} weight */
    times: (number, weight) => (weight ? `${number} × ${weight} kg` : `${number} tekrar`),
    /** @param {string} weight */
    lifted: (weight) => `toplam ${weight} kg`,
    again: "Yeniden yap",
    more: "Daha fazla göster",
    removeTitle: "Kalıcı olarak silinsin mi?",
    /** @param {string} name */
    removeProgram: (name) => `“${name}” silinir. Onunla yaptığınız antrenmanlar kalır.`,
    /** @param {string} name
     * @param {string} date */
    removeWorkout: (name, date) =>
      `${date} tarihli “${name}” silinir, ilerlemenizden de çıkar. Geri getirilemez.`,
    /** @param {string} name */
    removed: (name) => `“${name}” silindi.`,
    needs: {
      title: "Programa bir ad verin.",
      name: "Hangi egzersiz olduğunu yazın.",
      sets: "Set sayısını 1 ile 30 arasında bir tam sayı olarak yazın.",
      reps: "Tekrar sayısını 1 ile 9999 arasında bir tam sayı olarak yazın.",
      weight: "En çok 9999 olan bir ağırlık yazın ya da boş bırakın.",
      exercise: "En az bir egzersiz ekleyin.",
      ticked: "En az bir seti işaretleyin ya da antrenmanı silin.",
    },
    full: "Yalnızca 30 tane için yer var.",
    loadFailed: "Antrenmanlarınız okunamadı. Bu modülü kapatıp yeniden açın.",
  },
};
