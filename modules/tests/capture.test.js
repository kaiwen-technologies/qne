import { expect, test } from "vitest";
import { capture } from "../tasks/ui/capture.js";

const NOW = new Date(2027, 0, 6, 10, 0); // A Wednesday.
const read = (text) => {
  const found = capture(text, NOW);
  return found && [found.title, found.date.slice(5), found.time, found.repeat].join("|");
};

test("a day, a time and a repetition at the end are found in both languages", () => {
  for (const [text, expected] of [
    ["Dişçi yarın 15:00", "Dişçi|01-07|15:00|"],
    ["Dişçi 15:00 YARIN", "Dişçi|01-07|15:00|"],
    ["Annemi ara bugün", "Annemi ara|01-06||"],
    ["Rapor öbür gün saat 9", "Rapor|01-08|09:00|"],
    ["Toplantı cuma günü 14:30'da", "Toplantı|01-08|14:30|"],
    ["Toplantı çarşamba", "Toplantı|01-13||"],
    ["Toplantı haftaya cuma", "Toplantı|01-15||"],
    ["Fatura 3 gün sonra", "Fatura|01-09||"],
    ["Fatura 2 hafta sonra", "Fatura|01-20||"],
    ["Doğum günü 5 Ocak", "Doğum günü|01-05||"],
    ["Vize 31.03.2027", "Vize|03-31||"],
    ["Film akşam 8", "Film|01-06|20:00|"],
    ["Koşu sabah 7.30", "Koşu|01-07|07:30|"], // Today it is too late.
    ["İlaç her gün 09:00", "İlaç|01-07|09:00|daily"],
    ["Çöp her salı 20:00", "Çöp|01-12|20:00|weekly"],
    ["Spor her çarşamba 09:00", "Spor|01-13|09:00|weekly"],
    ["Spor her çarşamba 11:00", "Spor|01-06|11:00|weekly"],
    ["Kira 1 Şubat her ay", "Kira|02-01||monthly"],
    ["Call Ada tomorrow at 3pm", "Call Ada|01-07|15:00|"],
    ["Report on January 9", "Report|01-09||"],
    ["Report in 2 weeks", "Report|01-20||"],
    ["Stand-up every weekday at 9:15", "Stand-up|01-07|09:15|weekdays"],
    ["Film bu akşam 8", "Film|01-06|20:00|"],
    ["Toplantı bu cuma", "Toplantı|01-08||"],
    ["Toplantı bu çarşamba", "Toplantı|01-06||"],
    ["Toplantı önümüzdeki cuma", "Toplantı|01-08||"],
    ["Report by Friday", "Report|01-08||"],
    ["İlaç her sabah 9'da", "İlaç|01-07|09:00|daily"],
    ["Spor her akşam 20:00", "Spor|01-06|20:00|daily"],
    ["Yemek Ali ile yarın", "Yemek Ali ile|01-07||"],
    ["Lunch 12 pm", "Lunch|01-06|12:00|"],
  ])
    expect(read(text), text).toBe(expected);
  expect(capture("Tax 5 January", NOW).date).toBe("2028-01-05");
  expect(capture("Artık gün 29 Şubat", NOW).date).toBe("2028-02-29");
});

test("the rest is left as it was written", () => {
  for (const text of [
    "",
    "yarın",
    "Yarın için hazırlan",
    "Read Friday by Robinson",
    "31.02.2027 raporu",
    "Rapor 31.02.2027",
    "Rapor 25:00",
    "2 kilo elma al",
    "Bölüm 12",
    "Pay 15.30",
    "Water plants every 2 weeks",
    "Çiçek her 3 gün sonra",
    "Free trial for 30 days",
    "Buy food for tomorrow",
    "Geçen cuma",
    "Rapor geçen cuma",
    "Notes from last Friday",
    "Film akşam 12",
    "Film akşam 12:30",
    "Toplantı yarın 15:00 - 16:00",
    "Toplantı yarın 15:00 – 16:00",
    "Move Monday meeting to Friday",
  ])
    expect(read(text), text).toBeUndefined();
  // Only the last day counts.
  expect(read("Bugün yarın yarın")).toBe("Bugün yarın|01-07||");
});

test("weekdays begin after the weekend", () => {
  const { date } = capture("Work every weekday", new Date(2027, 0, 9, 10, 0));
  expect(date).toBe("2027-01-11");
});

test("a duration at the end is found, with or without a day", () => {
  const all = (text) => {
    const found = capture(text, NOW);
    return found && [found.title, found.date.slice(5), found.time, found.minutes].join("|");
  };
  for (const [text, expected] of [
    ["Rapor yaz 30 dk", "Rapor yaz|||30"],
    ["Rapor yaz yarın 2 saat", "Rapor yaz|01-07||120"],
    ["Rapor yaz 45 dakika yarın 15:00", "Rapor yaz|01-07|15:00|45"],
    ["Toplantı yarın saat 9 1 saat", "Toplantı|01-07|09:00|60"],
    ["Rapor 1,5 saat", "Rapor|||90"],
    ["Rapor 1 saat 30 dk.", "Rapor|||90"],
    ["Ütü yarım saat", "Ütü|||30"],
    ["Ders bir buçuk saat", "Ders|||90"],
    ["Write report for 2 hours", "Write report|||120"],
    ["Read half an hour tomorrow", "Read|01-07||30"],
    ["Call 15min", "Call|||15"],
    ["İlaç her 30 dk yarın", "İlaç her 30 dk|01-07||0"],
    ["Dişçi yarın", "Dişçi|01-07||0"],
    ["Rapor 1 sa 30 dk", "Rapor|||90"],
    ["Report 1h 30 min", "Report|||90"],
    // What is not taken as a duration does not hide the day.
    ["Rapor - 30 dk yarın", "Rapor - 30 dk|01-07||0"],
    ["Koşu sabah 30 dk yarın", "Koşu sabah 30 dk|01-07||0"],
    ["Set timer to 30 min today", "Set timer to 30 min|01-06||0"],
    ["Rapor 1 saat 15 dk yarın", "Rapor 1 saat 15 dk|01-07||0"],
  ])
    expect(all(text), text).toBe(expected);
  for (const text of [
    "Rapor 7 dk", // Cannot be chosen.
    "Rapor 0 dk",
    "Call back in 30 minutes",
    "Stretch every 2 hours",
    "Yürü günde 1 saat",
    "En az 1 saat",
    "30 dk",
    "Ara 2 saat sonra",
    "Rapor 1 saat 15 dk",
    "Report 1h 15 min",
    "Rapor 1 saat ve 30 dk",
    "Read a quarter of an hour",
    "Drink water once an hour",
    "Plan the next 30 minutes",
    "Rapor 2 veya 3 saat",
    "Ders yirmi bir saat",
  ])
    expect(all(text), text).toBeUndefined();
});
