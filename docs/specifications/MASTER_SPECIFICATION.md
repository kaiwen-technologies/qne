# Qne & Qore — Product & Architecture Master Specification

**Sürüm:** 1.0 — ürün planlama baseline · **Tarih:** 24 Aralık 2026 · **Durum:** Ürün planlaması kapalı; kapsam donduruldu; WP-00 teknik doğrulama açık; uygulama henüz geliştirilmedi.

Ürün adı Qne, bağımsız Semantic UI Engine adı Qore. Önceki Personal Workspace adı tarihsel çalışma adıdır. Marka ve paket adı uygunluğu henüz doğrulanmadı. Bu belge konuşulan kapsamı birleştirir. Kullanıcı tarafından benimsenen ürün özellikleri ile doğrulanması gereken teknik adaylar ayrıdır. Hiçbir performans hedefi ölçülmüş sonuç değildir.

## 1. Ürün vizyonu

Windows öncelikli, yerel çalışan, dinamik modüllü kişisel platform. Personal-first, Enterprise-ready: ilk ürün yalnızca Personal; Company ve organizasyona katılım geleceğe ayrılır. Ayrı uygulamalar yerine hedefler, görevler, alışkanlıklar, günlük, notlar, finans, spor, yazılım projeleri ve masaüstü araçları ortak bir çatı altında bulunur. Uygulama kapalı pencereyle sistem tepsisinde çalışabilir; tamamen sonlandırılırsa arka plan özellikleri durur. İnternet temel özellikler için zorunlu değildir. Yapay zekâ isteğe bağlıdır. Mobil ve cihazlar arası senkronizasyon daha sonra gelir.

İlkeler: local-first, privacy-first, modular-first, performance-first, voice-enabled, data portability, erişilebilirlik, güvenli varsayılanlar, ortak tasarım dili. Başarı ölçütü özellik sayısı değil günlük kullanım kolaylığı ve güvenilirliktir.

## 2. Uygulama kabuğu ve tasarım sistemi

- Ana ekran iki görünüm sunar: modül başlatıcısı ve kişiselleştirilebilir dashboard. Büyük kalıcı global sidebar yerine modül içi navigasyon, ana ekrana dönüş, global arama, bildirimler ve ayarlar.
- Dashboard kaydırılabilir kartlardan oluşur; ekleme, kaldırma, sürükleme, boyutlandırma, sabitleme, farklı düzenler (Personal, Developer, Study, Minimal). Widget Registry üzerinden modüller kendi kartlarını kaydeder. Görev ilerlemesi, heatmap, bütçe, hava durumu, takvim, hızlı yakalama, GitHub, CLI, ekran süresi, odak sayacı örnek kartlardır.
- React + TypeScript, shadcn/ui, Tailwind, Lucide React, Motion adayları. ElevenLabs UI ses dalgası, ses göstergesi, orb ve oynatıcı bileşenleri ortak tema tokenlarına uyarlanır; ElevenLabs API zorunlu değildir.
- İlk tasarım siyah-beyaz, daha sonra renkli hazır temalar ve Theme Studio: semantik renkler, modül accent, tipografi, yoğunluk, radius, gölge, animasyon, arka plan, sistem teması, JSON içe/dışa aktarım, varsayılana dönme.
- Özel titlebar: küçültme, büyütme, kapatma, sürükleme, çift tıklama, DPI ve çoklu ekran; Windows Snap uyumluluğu doğrulanır.
- Splash gerçek başlatma durumuna bağlı; gereksiz bekleme yok. Öneri: buton 120 ms, hover 150 ms, modal 200 ms, sayfa 250 ms, modül 300 ms. Reduced motion desteği.
- Ortak UX: otomatik kaydetme, güvenli optimistic UI, boş durum, skeleton, sağ tık menüsü, klavye navigasyonu, erişilebilir kontrast, hata kurtarma, undo toast, pencere boyutuna uyum. Ortak filtre, tarih seçici, form, editör, silme onayı.
- Merkezi Türkçe/İngilizce i18n; sabit metinleri bileşenlere gömmeme, yerel tarih/saat/para biçimleri.

## 3. İlk kurulum ve ayarlar

Kurulum sihirbazı: karşılama, yeni profil veya yedekten geri yükleme, ad/dil/bölge, tema, yalnızca Personal etkin; Company ve Join Organization seçilemez (Coming soon); Personal içinde Developer/Student/Minimal paket önerileri ve tek tek indirilebilir modül seçimi, donanım uyumluluğu, isteğe bağlı model indirme, bildirim/mikrofon/aktivite izinleri, başlangıç davranışı, veri konumu, bitiş. Sonradan yeniden çalıştırılabilir; veri silmez.

System Information: OS/arch, CPU, RAM, GPU/VRAM, depolama, uygulama veri boyutu, desteklenen yerel araçlar ve Ollama modelleri. Yalnızca gerekli konumlar taranır; tüm disk taranmaz. Windows ilk hedef, diğer platformlar için adaptör sınırları. Desteklenen sürümler ve minimum donanım testlerle belirlenir.

Ayarlar: General, Appearance, Language, Profiles, Modules, Shortcuts, Notifications, Speech, Models, Background Services, Activity & Privacy, Integrations, Sync & Devices, Data & Backup, Security, Performance, Updates, Diagnostics, About. Modül kapatıldığında ilgili arka plan işleri de durur. Profil verileri, medya, anahtarlar ve entegrasyon izinleri izole edilir.

## 4. Modüler mimari ve teknoloji adayları

Tauri 2 + Rust native core, React/TS/Vite frontend, pnpm workspace, SQLite (Rusqlite + sınırlı DB worker veya SQLx; benchmark ile seçim; WAL ve indeksler), Zustand, TanStack Query/Router/Virtual, Zod, React Hook Form, i18next, dnd-kit, React Grid Layout, Recharts, Tiptap, date-fns/rrule, cmdk. Rust: Tokio, Serde, sysinfo, image, zip, tracing, reqwest, UUIDv7, BLAKE3. Resmî Tauri updater, notification, global shortcut, autostart, dialog ve filesystem eklentileri değerlendirilir. Sürümler, lisanslar ve uyumluluk henüz doğrulanmadı.

Monorepo önerisi:

```text
apps/desktop/
apps/mobile/                 # ileride
apps/sync-server/            # ileride
modules/<module-id>/
packages/ui, theme, motion, i18n, contracts, module-sdk/
crates/core, storage, platform, security, speech/
docs/architecture, adr, work-packages/
```

Modül manifesti: id, version, nameKey, icon, accent, routes, widgets, actions, capabilities, migrations. Modül kendi domain/application/infrastructure/presentation, translations, test ve README dosyalarına sahip olabilir; küçük modüller için gereksiz klasörler oluşturulmaz. Dinamik runtime registry ve gerçekten indirilebilir modül paketleri zorunlu ürün kararıdır; tüm modülleri önceden paketleyip yalnızca etkinleştirme yaklaşımı terk edilmiştir. İlk doğrulama resmi imzalı modüllerle yapılır; üçüncü taraf kodu güvenlik kapısından sonra açılır. CLI scaffold (`pnpm module:create reading`) önerisi. Modüller birbirinin iç uygulamasına değil ortak sözleşmelere bağlanır.

React içi typed event bus, React–Rust arasında Tauri IPC commands/events/channels, Rust içinde Tokio kanalları. Aynı uygulama için WebSocket gereksiz. Kalıcı olaylar için transaction/outbox; gelecekte cihaz sync için HTTPS ve gerekirse WebSocket, AI streaming için kanal/SSE. Servisler başlangıçta modüler monolit içinde; her servis ayrı process değildir.

## 5. Navigation Registry, Action Registry ve sesli kontrol

Sayfalar tek bir route ağacında tanımlanır. Her route: id, parentId, path, titleKey, aliases, description, params, permissions, availability. Örnek: root → settings → appearance → themes. Aktif route ve navigation stack merkezi Context Engine üzerinden bilinir. Geri/ileri, üst sayfa, sonraki sayfa (tanımlı sıra varsa), doğrudan sayfaya gitme ortak navigasyon fonksiyonlarıyla yapılır. Her sayfaya özel fonksiyon yazılmaz. Dinamik route parametreleri (not ID, tarih, proje) doğrulanır.

Action Registry ayrı fakat bağlantılıdır: action ID, açıklama, takma adlar, parametre şeması, risk, izin, onay gereksinimi, handler, varsa undo. Fare, klavye, command palette, ses, makro, otomasyon ve gelecekte AI aynı typed action üzerinden çalışır. UI üzerinde koordinatla tıklama yerine doğrudan handler çağrılır. Aktif ekran, seçili nesne, odaklanan alan, profil ve önceki komut bağlam sağlar.

Intent çözümleme: önce birebir eşleşme ve kalıplar, sonra fuzzy arama, gerekirse yerel embedding ile anlamsal sıralama. Route/action açıklamalarının embeddingleri önceden hesaplanabilir; adaylar bağlam ve izinle filtrelenir. E5-small ve multilingual MiniLM teknik adaylar; Türkçe test gerekli. Belirsizlikte seçim sorulur, düşük güvenle işlem yapılmaz. Silme, script, dışa veri gönderme gibi riskli eylemler onay ister. Dikte modu ile komut modu ayrı tutulur.

Örnek: “Bugünkü günlüğümü aç” → journal.today route; “geri dön” → navigation.back; “koyu moda geç” → settings.theme.set; “bunu tamamla” → aktif seçili görevin typed action'ı. Her route veya action'ın sesle açılabilir olması otomatik olarak sınırsız yetki anlamına gelmez.

## 6. Speech Service ve global dikte

Türkçe odaklı, çevrimdışı, CPU öncelikli streaming STT ilk geliştirme aşamalarından biri. CPAL audio capture, resampling/VAD, sherpa-onnx Rust API ve Zipformer adayları. Seda v0.2 (66.1M), Seda Tiny (4.5M), Turkish STT 66M v2 ve Duyu Small önceki araştırmada belirlenen adaylardır; lisans, model formatı, noktalama, hızlı konuşma, teknik kelimeler ve gerçek dikte performansı test edilmeden seçim yapılmaz. Kendi Kaiwen Speech modeli daha sonra provider adaptörüyle eklenebilir.

Push-to-talk, toggle, inline mikrofon, global dikte, quick voice note, ses dosyası transkripsiyonu, uzun konuşma modu. Ekran altında küçük overlay: waveform, süre, dinleniyor/işleniyor/durduruldu durumları, iptal. Aktif Windows uygulamasına metin aktarımı kontrollü; parola alanları ve erişim kısıtları dikkate alınır. Mikrofon yalnızca başlatılan oturumda aktif.

Kısmi metin ve nihai düzeltme, noktalama, büyük harf, sayı/tarih/para biçimlendirme, kişisel sözlük (Kaiwen, shadcn, Tauri, Rust, Claude Code gibi terimler). Hotword desteği varsa kullanılır; yanlış otomatik düzeltme engellenir. Sesli noktalama komutları isteğe bağlı.

Model Manager: model katalogları, boyut/lisans/sürüm, indir/duraklat/devam, hash doğrulama, güncelleme, silme, yerel model içe aktarma, CPU/GPU seçimi, warm/idle unload. Model ağırlıkları EXE içine gömülmez; kurulumda isteğe bağlı indirme. Modeller yeniden indirilebilir, kişisel sözlük yedeklenir. Hedefler (ölçülmemiş): warm başlangıç <200 ms, ilk kısmi metin <500 ms, konuşma bitişi sonrası final <500 ms, ek RAM <300 MB; doğruluk ve gecikme birlikte değerlendirilir.

## 7. Speech Dataset Studio ve Google Drive arşivi

İsteğe bağlı kişisel veri toplama: dikte, sesli komut, serbest konuşma. Ham ses FLAC, ham STT metni, düzeltilmiş/doğrulanmış metin, intent, model sürümü, sample rate, süre, dil, kayıt türü, etiket durumu, işlem sonucu ve benzersiz sample ID. Model çıktısı otomatik olarak ground truth sayılmaz. Intent doğrulaması transkripsiyon doğrulamasından ayrıdır. Dinleme, düzeltme, toplu inceleme, kalite filtreleri, istatistik, JSONL/CSV ve ses dışa aktarımı. Tek konuşmacılı veri kişiselleştirme için değerlidir; genel Türkçe temsil etmez.

Google Drive hesabı uygulama içinden OAuth ile bağlanır. En dar gerekli erişim kapsamı, örneğin uygulamanın oluşturduğu/seçilen dosyalara erişim değerlendirilir. Token OS güvenli depolamada saklanır. Kullanıcı seçtiği klasöre arşivler; bu tasarım mevcut Drive hesabına erişildiği anlamına gelmez.

```text
PersonalWorkspace/SpeechDataset/<profile-id>/
  manifest.json
  shards/2026/12/<batch-id>/
    audio/<sample-id>.flac
    labels.jsonl
    checksums.json
```

Önerilen akış: local → queued → uploading → uploaded → verified → archived → optional local purge. Kesintide resumable upload, retry/backoff, benzersiz batch ID, hash/size ve manifest doğrulama, uzaktan okunabilirlik kontrolü. Yerel dosyalar ancak doğrulanmış yükleme ve kullanıcı tarafından etkinleştirilmiş temizleme politikası sonrası silinir; başarısızlıkta asla silinmez. Yerelde küçük metadata/index ve Drive file ID kalır. Arşivden geri indirme, yinelenen kayıt engelleme, kota ve hata ekranı. Arşiv ile çift yönlü sync farklıdır; ilk aşamada tek yönlü arşiv yeterli. İsteğe bağlı istemci tarafı şifreleme; anahtar kaybı ve eğitim erişimi tasarlanır. Drive tek kopya olursa yedeklilik azalır; ikinci kopya önerilir.

Hassas dikte, parola, üçüncü kişi konuşması ve toplantı kayıtları varsayılan olarak dataset dışında. Açık opt-in, oturum bazlı kayıt kontrolü, silme ve dışa aktarma. Toplantı kaydı için katılımcı izni. Günde 20 dakika, 365 gün yaklaşık 122 saat ham ses; doğrulanmış etiket miktarı daha az olabilir.

## 8. Masaüstü yakalama, OCR ve ortak editör

Quick Capture: global kısayol ile metin, ses, ekran bölgesi, aktif pencere, tüm ekran, dosya, pano, bağlantı. Kendi screenshot overlay'imiz seçili bölgeyi yakalar; ok, dikdörtgen, metin, blur, kırpma, açıklama, sesli not, kaynak linki, etiket. Notes, Journal (bugünün sayfası), Projects, Tasks, Vision, Gallery veya Inbox'a gönderme; kopyala/kaydet. Windows Print Screen olaylarının tamamı güvenilir algılanamayabilir; kendi kısayolumuz öncelikli. xcap/Windows Graphics Capture adayları.

OCR yalnızca talep üzerine; Tesseract Fast Türkçe paketi ilk aday, Windows OCR dağıtım uyumluluğu ve PaddleOCR maliyeti test edilir. Sürekli ekran taraması yok. OCR sonucu düzenlenebilir, orijinal görselle bağlantılı, arama indeksine isteğe bağlı dahil. Ağır motor varsayılan değil.

Universal Editor: Tiptap adayı, Markdown, rich text, link, görsel, dosya, checklist, tablo, dikte, autosave, sürüm geçmişi. Ortak Asset Manager: dosyayı yönetilen alana kopyala (varsayılan) veya dış dosyaya linkle; hash dedup, thumbnail, referans sayımı, kayıp dosya kontrolü. Clipboard Actions seçili metni nota/göreve dönüştürür; clipboard history isteğe bağlı, hassas içerik hariç. Web Clipper ve File Watcher yalnızca izinli kaynaklarda.

## 9. Modüller ve kullanıcı deneyimleri

### Vision Board & Goals
2027 ve sonraki yıllar için board, şablonlar, sürükle/boyutlandır, fotoğraf/video/metin/alinti/hedef kartları, otomatik düzen, tam ekran, PNG export. Hedefler yıllık/aylık/haftalık/günlük, sayısal veya tamamlanma bazlı; görev, alışkanlık, fitness ve proje bağlantıları. Bir antrenmanın tamamlanması bağlı hedefi ve alışkanlığı güncelleyebilir; çift sayım engellenir.

### Tasks, Habits, Planner, Calendar
Tek seferlik, tarihsiz, deadline, zamanlanmış, tekrarlanan, süre/miktar, alt görev ve bağımlılık. Global tasks görünümü. Recurrence/timezone merkezi; geçmiş tamamlamalar korunur. Alışkanlık streak, günlük/aylık/yıllık hedef, GitHub tarzı heatmap; streak ve genel aktivite ayrı metrikler. Takvim gün/hafta/ay, görev ve etkinlikler, ICS içe/dışa aktarım, gelecekte harici takvim. Focus/Pomodoro ve zaman takibi. Inbox hızlı yakalama ve sonradan sınıflandırma.

### Notes & Journal
Ayrı modüller, ortak editör. Notes klasör, sabit not, etiket, arama, backlink, ekler, şablon. Journal takvim, her gün içinde saat damgalı birden çok kayıt, ruh hali isteğe bağlı, fotoğraf, ses, link, günlük şablonu, geçmiş günler, bugüne hızlı erişim. Meeting Notes izinli kayıt, zaman damgalı transkripsiyon, notlar; otomatik AI özeti ileride. Version History, undo/redo, trash/recovery.

### Life Timeline, Insights, Review
Gün bazında tüm modül aktiviteleri; heatmap filtreleri ve güne tıklayınca görevler, notlar, spor, harcama, GitHub, focus, ekran süresi. PC Activity Monitor: foreground app, idle, aktif kullanım, uygulama ve site süresi (domain için izinli browser extension), tuş basımı ve fare toplamları. Ham tuşlar veya yazılan metinler kaydedilmez; kelime sayımı güvenilir biçimde mümkün değilse gösterilmez. İsteğe bağlı, duraklat/sil, yerel toplulaştırma. Daily Briefing sabah görev/hava/etkinlik; Evening Review ve haftalık/aylık değerlendirme.

### Finance, Fitness, Gallery
Finance: gelir/gider, kategori, bütçe, borç, abonelik, hedef, dönem raporu ve CSV. Fitness: program, egzersiz, set/tekrar/ağırlık, antrenman geçmişi, ilerleme ve hedef bağlantıları. Gallery: yönetilen medya, etiket, koleksiyon, referanslar; otomatik thumbnail. Ayrıntılı UX ve veri şemaları sonraki modül spesifikasyonlarında.

### Projects, GitHub, Developer Hub, Prompt Library
Projeler: görevler, notlar, bağlantılar, repo, durum, kararlar, çalışma süresi. Project Launcher seçilen klasör, IDE, terminal, GitHub, notlar ve focus oturumu açar. GitHub REST/GraphQL: contribution calendar, commits, PR/issues/releases, cache; contribution ve commit sayısı ayrı. İleride yerel git aktivitesi. Developer Hub Claude Code, Codex, Antigravity ve Ollama için capability-based adaptörler, kurulu sürüm algılama, session/history, prompt templates, proje context, task queue, output, approval. Kota yalnızca resmî erişim varsa gösterilir; tahmin ayrı. Kısa prompt düşük kota garantisi değildir. Shell injection ve dosya erişimi sınırları. Prompt Library değişkenli şablonlar, sürüm, etiket, kopyalama; CLI olmadan da çalışır.

### Diğer genişleme modülleri
Learning, Knowledge, Ideas, Decisions, Reading, Wishlist, Subscriptions, Sleep (manuel), Countdown, Time Tracker. Bunlar kesin ilk sürüm kapsamı değildir. Modül sayısı değil ortak altyapı ve gerçek kullanım önceliklidir.

## 10. Global üretkenlik ve otomasyon

Command Palette, Universal Search (SQLite FTS5; profil ve izin filtreleri), Global Tags, Favorites, Universal Links/deep links, Smart Collections (dinamik filtreler), Template Library, Trash & Recovery, Undo/Redo, Version History, Workspace Sessions (önceki açık ekranlar), Workspace Modes (ders/geliştirme/kişisel), Focus Mode, Import Center (JSON/CSV/Markdown/ICS), Data Health, Privacy Dashboard, Diagnostics, Safe Mode.

Global kısayollar değiştirilebilir ve kapatılabilir; çakışma kontrolü. Öneriler: Ctrl+Shift+Space palette, Ctrl+Alt+Space dikte, Ctrl+Shift+S capture, Ctrl+Shift+N not, Ctrl+Shift+T görev, Ctrl+Shift+V pano, Ctrl+Shift+J günlük, Ctrl+Shift+F focus. Bunlar kesin varsayılan değildir.

Automation Engine: WHEN tetikleyici, IF koşul, THEN typed action. Modüller kendi trigger/condition/action şemalarını kaydeder. Örnek: antrenman tamamlandı → bağlı alışkanlık ve hedef güncelle; yağış olasılığı eşik üstünde → şemsiye bildirimi. AND/OR, zamanlama, gecikme, tekrar, test modu, geçmiş, hata ve retry. Döngü önleme, idempotence, izin ve onay, rate limit. Open-Meteo aday hava sağlayıcısı; manuel konum veya izinli konum, cache ve güncellik. İnternet yoksa eski veri açıkça belirtilir.

Macro Studio: Basic (hotkeys/hotstrings), Visual (sıralı action builder), Advanced (AHK v2, PowerShell veya Rhai adayları). Text Expansion: ;dt → güncel tarih, ;time → saat, ;journal → günlük şablonu. Dinamik değişkenler date/time/datetime/clipboard/profile.name/uuid/cursor/selected_text. Kısa tetikleyici tamponu, genel keylogging yok, hassas alanlarda mümkün olduğunca devre dışı. Kullanıcı scriptleri varsayılan kapalı, ayrı izinler, çalışma dizini, timeout, iptal, güvenli argümanlar, log redaction; sınırsız shell erişimi verilmez. Macro Studio ve Automation Engine aynı Action Registry'yi paylaşır.

## 11. Bildirimler ve arka plan servisleri

Global notification center: okunmuş/okunmamış, filtre, geçmiş, snooze, sessiz saatler, öncelik. Bildirime tıklayınca ilgili modül ve nesneye deep link. Uygulama içi sağ alt toast (başarı/hata/undo) ile Windows native notification ayrı. İleride mobil push. Merkezi scheduler tekrar, missed reminders ve saat dilimi yönetir.

Background Service Manager: global shortcuts, text expansion, dictation, activity monitor, notifications, automation, dataset collection, clipboard, update checker. Her biri aç/kapat, başlangıçta çalıştır, durum ve kaynak kullanımı. Tray, isteğe bağlı autostart. Model ve OCR ihtiyaç dışında unload; gizli pencere gereksiz render yapmaz.

## 12. Güvenlik, şifreleme ve profiller

Uygulama giriş parolası, otomatik kilit, OS kimlik doğrulama adayı. UI kilidi gerçek disk şifrelemesinden ayrıdır. Profil başına ayrı veri/anahtar/medya/izin. OS Credential Store/DPAPI tokenlar için; SQLCipher AES-256 veritabanı, AES-256-GCM veya XChaCha20-Poly1305 medya/yedek, Argon2id parola türetme adayları. Standart ve Private Vault seçenekleri değerlendirilebilir. Anahtar kurtarma ve parola unutma davranışı açıkça tasarlanır.

Post-quantum: ML-KEM (Kyber, FIPS 203) anahtar kapsülleme, ML-DSA (FIPS 204) ve SLH-DSA (FIPS 205) imza; AES-256 yerel veri için uygundur. ML-KEM yerel dosya şifrelemesinin yerine geçmez. Gelecekte cihaz eşleştirme/sync için standart hibrit protokoller değerlendirilebilir. Crypto agility: algoritma ve format sürümü, migration, test vektörleri, hazır denetlenmiş kütüphaneler; özel kriptografi yok. TLS, Tauri capability sınırları, imzalı updater, least privilege, hassas log temizliği. RustCrypto, SQLCipher, liboqs adayları. Güvenlik ve performans doğrulaması gerekli.

## 13. Veri taşınabilirliği, yedek ve mobil

Native Snapshot hızlı aynı uygulama geri yükleme; Portable Archive platform bağımsız ZIP tabanlı sürümlü format (geçici .workspace uzantısı). Manifest, profile/settings, module JSON, assets, themes, checksums, schema version. Varsayılan medya dahil, cache/log/model ağırlıkları hariç; token/API anahtarı varsayılan hariç. Seçmeli export, şifreli yedek, otomatik zamanlama/retention, doğrulama, restore preview, migration ve rollback. Dosya referansları ve thumbnail yeniden oluşturma. JSON/CSV/Markdown/ICS gibi açık formatlar.

Desktop SQLite, ileride iPhone PWA IndexedDB/Dexie. Mobil son aşama; şimdiden stable IDs, revision, timestamps, tombstones, conflict policy ve sync contract tasarlanır. PC açıkken LAN veya güvenli ağ üzerinden sync; PC kapalıyken telefon yerelde değişiklik biriktirir. Uzaktan erişim ve zamanında push için sürekli erişilebilir servis gerekebilir. Tailscale, kendi Rust server veya Supabase adayları. iOS PWA ev ekranına kurulum ve offline destek; tarayıcı depolaması yedek yerine geçmez. Native iOS imzalama/dağıtım kısıtları ayrıca incelenir. Drive dataset arşivi genel uygulama sync ile karıştırılmaz.

## 14. Gelecekte AI ve entegrasyonlar

AI Gateway genişleme noktası: local Ollama, cloud API, CLI provider. Asistan adı özelleştirilebilir (Dot örnek). Model algılama, bütçe, cache, izinli context, modül bazlı read/write, onay, kaynak tüketimi. Kaiwen Gateway/Memory/Speech ileride adaptör olabilir. Deterministik görevlerde LLM zorunlu değil. AI kapalıyken model RAM tüketmemeli. Integration SDK: provider capabilities, auth, rate limit, sync, event, widget, action, hata/diagnostic sözleşmeleri. İlk aşamada gerçek AI ajan çalıştırma yok.

## 15. Merkezi bileşen kataloğu

Shell/Module Registry, Navigation Registry, Action Registry, Context Engine, Intent Resolver, Embedding Service, Theme/Motion/i18n, Settings/Profile, Storage/Event Bus, Scheduler/Notifications, Shortcut/Overlay, Dashboard/Widget Registry, Search/Tags/Links, Editor/History, Assets/Capture/OCR/Clipboard, Audio/Speech/Dictionary/Model Manager, Dataset Collector/Studio/Drive Archive, Automation/Macro/Text Expansion/Script Runtime, Process Manager/CLI Adapter/Usage Monitor, Workspace/Prompt Engine, Activity/Timeline, Security/Crypto Provider, Backup/Import/Export, Integration/Weather, Sync, Updater, Diagnostics/Data Health/Background Service Manager. Bunlar mantıksal sorumluluklardır; ayrı process veya baştan ağır framework gerektirmez.

## 16. Performans, kalite ve yayın mühendisliği

Önerilen ölçülmemiş hedefler: arka plan 50–100 MB, normal 100–200 MB, ağır ekran 200–350 MB, idle CPU yaklaşık %0–1, warm startup yaklaşık 1 saniye. WebView dahil tüm process ağacı ölçülür. Lazy route/code splitting, kullanılmayan UI unmount, virtualization, thumbnail, event-driven Rust, tek scheduler, SQLite WAL/index, gereksiz polling yok, transform/opacity animasyonları. Donanım çeşitliliğinde benchmark; hedefler ölçümle revize edilir.

GitHub repo, SemVer, Conventional Commits, feature branch/PR, CI, Vitest/Playwright/Rust testleri, Windows paket testleri, migration/restore/security testleri, ADR, changelog. NSIS/MSI adayları, imzalı Tauri Updater, startup ve örneğin 6 saatlik ayarlanabilir kontrol, manuel kontrol, indirme/doğrulama/kurulum/restart ilerlemesi, release notes. Stable/Beta/Nightly ileride. Kişisel veri repo ve loglara girmez. Safe Mode sorunlu modül/servisleri kapatır, kurtarma ve diagnostic export sağlar. CI ve güvenlik ilk günden; son aşamada ek kapsamlı doğrulama.

## 17. Kontrollü geliştirme planı (v0.4)

| WP | Kapsam | Repository |
|---|---|---|
| WP-00 | Mimari, tehdit modeli, dinamik modül izolasyonu, SQLite/SQLCipher, Qore sözleşmeleri ve job queue teknik spike | qne, qore, qne-registry |
| WP-01 | Engineering foundation: Tauri/Rust/React, CI, test, sürümleme, sözleşmeler | Tümü |
| WP-02 | Minimum Rust Core: storage, identity, security, settings, events, jobs | qne |
| WP-03 | Dynamic Module Proof: SDK, katalog, iki örnek modül, kurulum/güncelleme/kaldırma | qne, qne-registry |
| WP-04 | Qore MVP: graph, registry, context, typed resolver, host adapter | qore, qne |
| WP-05 | Application Experience: onboarding, titlebar, dashboard, dock, theme, i18n, store | qne |
| WP-06 | Speech Integration: Türkçe STT, dikte, model manager, embedding ve voice control | qne, qore |
| WP-07 | İlk kişisel modüller: Notes, Tasks, Habits, Journal, Vision Board, Goals, ortak editor/capture | qne |
| WP-08 | Fitness, Finance, Calendar, Focus, Timeline, Dataset Studio/Drive, Insights, GitHub, Projects, Prompt Library, Mail Monitor/OAuth, Developer Hub, Gallery, Macro/Automation/Text Expansion | qne |
| WP-09 | Reliability & Release: security, performance, backup/restore, migrations, accessibility, updater, Personal v1.0 | Tümü |

WP-08 alt paketlere bölünür; tüm özellikler v1.0 için zorunlu değildir. WP sırası bağımlılık grafiğidir, katı seri yürütme değildir. Bağımsız işler paralel yürütülebilir. Güvenlik ve test her WP içinde uygulanır. Mobil, AI ve Company geliştirmesi Personal sonrası ayrı kapsamdır. Ayrıntılı kabul ve koordinasyon kuralları bölüm 37'de yer alır.

## 18. Açık kararlar ve doğrulama listesi

Ürün adı/marka, ilk sürüm modül kapsamı, varsayılan kısayollar, STT modeli ve lisansı, Türkçe embedding doğruluğu, OCR motoru, ElevenLabs UI bileşenleri, Windows global dikte/klavye/screenshot ve Snap davranışı, CLI yetenekleri/kota erişimi, Drive OAuth ve arşiv geri yükleme, şifreleme/anahtar kurtarma, portable schema, mobil sync conflict policy, minimum donanım, ölçülmüş performans, updater imzalama ve dağıtım. Bunların hiçbiri tamamlanmış uygulama özelliği olarak değerlendirilmemelidir.

Bir sonraki çalışma: seçilen marka isimlerinin uygunluğunu ve ilk sürüm sınırını doğrulamak; ardından modül bazlı ayrıntılı UX ve veri sözleşmeleri, teknik spike'lar ve WP-00 kapanışı. Bu belge yaşayan referans olarak sürümlenir.


## 19. Kimlik, çalışma alanları ve gelecekte kurumsal kullanım

**Karar:** local-first, sunucu isteğe bağlı. Yerel profil oluşturmak için Google hesabı veya internet gerekmez. Yalnızca Personal etkin ürün seçeneğidir; Developer, Student ve Minimal kişisel koleksiyonlardır; Company ve Join Organization geleceğe ayrılmış, seçilemeyen seçeneklerdir; yönetici bir profil türü değil, üyelik rolüdür. Aynı kullanıcı birden fazla çalışma alanına sahip olabilir. Profil adı, avatar, dil, tema ve kişisel tercihler düzenlenebilir.

| Kimlik | Anlam |
|---|---|
| user_id | Kullanıcı kimliği; yerel kimlik daha sonra sunucu hesabına bağlanabilir |
| profile_id | Yerel profil ve veri sınırı |
| workspace_id | Kişisel veya şirket çalışma alanı |
| organization_id / membership_id | Gelecekte şirket ve üyelik ilişkisi |
| device_id / installation_id | Rastgele cihaz ve kurulum kimliği; donanım seri numarası kullanılmaz |
| session_id | Oturum ve yetkilendirme bağlamı |

Cihaz kaydı için güvenli anahtar çifti, cihaz adı, OS, uygulama sürümü, son erişim ve senkronizasyon bilgisi. Yedekten geri yükleme yeni cihaz kimliği üretmeli; özel cihaz anahtarı taşınabilir yedeğe konmamalı. Gelecekte cihaz iptali sunucu erişimini keser, offline veriyi uzaktan silmeyi garanti etmez.

Kişisel ve şirket verileri ayrı depolama/anahtar/izin sınırları içinde kalır. Arama, bildirim, ses, dataset, otomasyon, yedek ve AI aynı sınırları uygular. Owner/Admin/Manager/Employee/Guest/Custom Role gelecekteki RBAC adaylarıdır; yerel rol etiketi gerçek sunucu yetkilendirmesi değildir. Şirket kataloğu, davet, çalışanlar, ekipler, proje, doküman, wiki, toplantı, CRM, onay, varlık, rapor ve Admin Center ileriki modüllerdir. Çalışan aktivite takibi varsayılan kapalı ve kişisel veriden ayrıdır.

Dört dağıtım biçimi: Local Mode (ilk sürüm), Personal Sync, Self-hosted Server, Managed Cloud. Axum/PostgreSQL olası backend; şimdi geliştirilmez. Çok kullanıcılı oturum, şirket üyeliği, eşzamanlı düzenleme ve uzaktan erişim gerçek backend/kimlik altyapısı gerektirir. Sync sözleşmeleri revision, tombstone, operation ID, çatışma ve yetki kontrolünü içermeli.

## 20. Universal Dock ve harici araç entegrasyonu

Root ekranında özelleştirilebilir görev çubuğu/dock: dahili modül, route, widget, web sitesi, yerel uygulama, klasör, dosya, CLI, makro ve action kısayolları. Sürükle-bırak, sıra, ayırıcı, grup, ikon boyutu, konum, otomatik gizleme, özel ikon. Google, Colab, ChatGPT, GitHub, VS Code örnekleri. Favicon ve OS ikonları önbelleğe alınır; ağ yoksa yerel fallback. Harici siteler varsayılan tarayıcıda açılır; keyfi URL şemaları ve shell komutları doğrulanır. Her kısayol semantik graph'a izinli bir hedef olarak eklenebilir.

External Activity widget: GitHub Actions, Drive transferleri, CLI işleri ve kendi Colab notebook'larından açıkça gönderilen ilerleme/hata/tamamlanma olayları. Colab için genel notebook izleme API'si varmış gibi davranılmaz; notebook adaptörü veya desteklenen resmi API doğrulanır. Uzaktaki notebook'un offline PC'ye bildirim ulaştırması için ileride erişilebilir relay gerekebilir. Uygulama işletim sisteminin veya tarayıcının yerine geçmez.

## 21. Mail Monitor ve OAuth Integration Manager

Tam Gmail istemcisi yerine seçici Mail Monitor. Gmail API sorguları (from:, subject:, is:unread, tarih, etiket) ve gerekli mesaj önizlemeleri; bütün arşiv veya ekler varsayılan indirilmez. Birden fazla hesap, akıllı filtreler, takip kuralları, eşleşen mail bildirimi, Gmail'de açma, görev/not/takvim bağlantısı. Tam editör/gönderme daha sonra. İlk senkronizasyon için kullanıcı seçimiyle geçmiş sınırı; message ID + rule ID ile bildirim tekilleştirme. Önbellek süresi ve silme ayarı.

Google OAuth masaüstü sistem tarayıcısı + PKCE; Gmail, Drive, Calendar, Contacts, Tasks ayrı izinler. En az scope, token güvenli OS deposu, yenileme, iptal, hesap değiştirme, profil/workspace izolasyonu. Gmail restricted scope doğrulama koşulları ve Google dağıtım politikaları yayın öncesi incelenir. Local polling merkezi job scheduler üzerinden; Gmail watch/Pub/Sub gelecekte sunuculu modda değerlendirilebilir. OAuth iptalinde sonsuz retry yok. Outlook vb. sağlayıcılar aynı SDK'ya bağlanabilir. E-posta HTML ve ekleri güvenilmeyen veri; script çalıştırma yok, uzaktan izleme görselleri varsayılan engellenebilir.

## 22. Async Job Engine, Connectivity ve Activity Center

**Karar:** tüm ağ ve uzun süreli işlemler ortak Rust çekirdeği üzerinden; her modül ayrı retry/HTTP altyapısı yazmaz. UI yerel veriyle açılır, ağ işlemleri arka planda başlar. Ağ yoksa kurulum ve temel çalışma bloke olmaz. Tokio async I/O, bounded worker pool ve CPU yoğun işlerin ayrı yürütülmesi; tek scheduler, semaphore, cancellation token adayları.

Kalıcı SQLite job kaydı: job_id, type, owner_module, workspace_id, payload_ref, state, priority, attempt, next_attempt_at, dependency_ids, idempotency_key, checkpoint, lease/heartbeat, progress, error_class, timestamps. Hassas payload ve token loglanmaz. Durumlar queued/running/waiting_network/retry_scheduled/paused/auth_required/failed/completed/cancelled. Çökme sonrası lease kurtarma, tekrar çalıştırma ve idempotency; dış servislerde exactly-once garanti edilmez, sağlayıcı destekliyorsa idempotency key veya reconciliation kullanılır.

Connectivity Manager ağ bağlantısı ile servis erişimini ayırır: online/offline/reconnecting/limited/service unavailable/auth required. OS ağ olayı ve sınırlı probe; bağlantı dönünce kontrollü yeniden başlatma. Exponential backoff + jitter örneği 2,4,8,16,32,64,128,256,300 saniye; ayarlanabilir üst sınır, HTTP Retry-After öncelikli. Offline işler kullanıcı iptal edene kadar bekleyebilir; kalıcı hata, geçersiz dosya, izin, disk yetersizliği ve iptal edilmiş OAuth için kullanıcı müdahalesi. Sonsuz yoğun polling yok.

Transfer Manager resumable download/upload (sağlayıcı destekliyorsa), checksum, geçici dosya, disk kontrolü, atomik finalize. Drive dataset zinciri Upload → Verify → Commit Archive Index → Local Cleanup; yerel silme yalnızca doğrulanmış arşiv ve kullanıcı tercihiyle. Tek Drive kopyası yedeklilik değildir.

Activity Center bildirim merkezinden ayrı: model indirme, modül kurulum/güncelleme, Drive, GitHub, mail, OCR, yedek, CLI; ilerleme, hata, tekrar deneme, duraklat/iptal (iş destekliyorsa), geçmiş ve ayrıntı. Notification Service typed event + workspace üzerinden in-app toast, OS bildirimi, global merkez ve gelecekte push üretir; deep link, tekilleştirme, sessiz saatler. Resource Governor CPU/ağ/disk/pil/ölçülü ağ ve eşzamanlılık sınırları, foreground önceliği, model unload, graceful shutdown. Tamamen kapalı uygulama iş yapmaz; tray/autostart isteğe bağlıdır.

## 23. Dinamik modül paketleri ve sunucusuz mağaza

**Karar:** core installer yalnızca kabuk, runtime, temel güvenlik/depolama/ayarlar, mağaza ve ortak altyapıyı içerir. İsteğe bağlı modüller ve model ağırlıkları sonradan gerçekten indirilir. Kurulum koleksiyonları öneridir; kullanıcı tek tek seçer. Offline kurulumda seçilenler kalıcı kuyruğa alınır; yerel paket import da mümkün olmalıdır. Mağaza kategori, arama, izin, yayıncı, sürüm, boyut, bağımlılık, changelog, güncelleme ve kurulu modül durumunu gösterir.

GitHub Releases paketleri, GitHub Pages veya statik repository katalog dağıtımı; kendi backend sunucusu gerekmez. Official Store, incelenmiş Community Store ve açık uyarılı Manual Install (yerel paket/GitHub URL). Katalog PR ile katkı, CI schema/test/izin kontrolü, insan incelemesi; geliştirici kaynak kodunu PR ile gönderir; merkezi CI dağıtım çıktısını üretir (bölüm 46). Uygulama içinden yayınlama ileride GitHub OAuth ve PR akışıyla mümkün; otomatik güven onayı değildir. Statik katalog cache, ETag, rate limit ve offline son bilinen katalog. GitHub hizmet limitleri ve kullanılabilirliği dış bağımlılıktır. Merkezi hesap/ücretli lisanslama/canlı işbirliği için ayrı altyapı gerekebilir.

Paket formatı geçici `.wmod`: manifest.json, frontend bundle veya declarative UI, migrations, assets, locales, permission declarations, checksums, signature. Manifest: namespaced id, publisher, version, SDK/core version range, platform, entrypoint, dependency/optional integration, routes/actions/widgets/semantic metadata, events, search providers, automation triggers/actions, permissions, data schema, backup/export hooks. Katalog sürümü, paket digest, yayıncı anahtarı ve iptal listesi imzalı olmalı; güven kökü core içinde. Hash tek başına yayıncı doğrulaması değildir. Anahtar rotasyonu, downgrade/rollback koruması, eski katalog uyarısı ve offline revocation sınırı tasarlanır.

Kurulum: resolve → download → signature/hash/compatibility verify → güvenli staging (path traversal, zip bomb, symlink kontrolü) → migration transaction → registry commit → activate. Hata halinde yarım paket görünmez; veri migrasyonu geri dönüşü test edilir. Bağımlılık döngüsü ve sürüm çakışması kontrol edilir. Disable arka plan işlerini durdurur; uninstall paketi kaldırır veriyi korur; delete data açık onay ister. Aktif iş ve açık route güvenle kapatılır; kaldırılan hedeflere deep link fallback. Güncelleme atomik, gerektiğinde yeniden başlatma; bağımsız core/module/model sürümleri. Safe Mode üçüncü taraf modülleri çalıştırmadan açılır.

Üç seviye: declarative JSON + host kontrollü hazır UI (en düşük risk); resmi güvenilir JS/TS paketleri; ileri seviye izole JS/WASM (teknik spike sonrası). Rust native DLL varsayılan değil; ABI ve süreç güvenliği riski. Tauri capability tek başına aynı WebView içindeki modülleri birbirinden izole etmez. Güvenilmeyen kod ana React realm'e yüklenmez; ayrı origin/iframe veya WebView ve dar mesaj köprüsü, WASM için host imports/limitler değerlendirilir. IPC kimliği host tarafından bağlanır, modülün beyan ettiği ID'ye güvenilmez. CSP, network/storage/clipboard/process izinleri, kota ve timeout; üçüncü taraf kodu gerçek izolasyon testi geçmeden yayımlanmaz. Resmi modüllerde bile en az yetki. Declarative paketler de schema doğrulaması ve güvenli action allowlist gerektirir.

SDK/CLI: `workspace module create`, `dev`, `test`, `build`, `validate`, `publish`. Ortak UI tokenları ve React runtime sürümü, typed API, migration ve lifecycle sözleşmesi. Örnek iki paket (Notes Lite ve Counter/Habits Lite) ile kurulum, bağımlılık, güncelleme, kaldırma, veri koruma, izin ve offline retry kanıtlanmadan büyük modüllere geçilmez. Topluluk mağazası ilk MVP'nin zorunlu yayın özelliği değildir; dinamik resmi paketler temel gereksinimdir.

## 24. Bağımsız Semantic UI Engine — ürün ve SDK tasarımı

**Yeni temel karar:** motor Personal Workspace'e özel bir modül değil, başka uygulamalara entegre edilebilen bağımsız, yerel ve LLM gerektirmeyen bir kütüphane/SDK olmalıdır. Personal Workspace ilk host uygulamasıdır. Motorun seçilen adı Qore; ayrı repository ve bağımsız sürüm planı kabul edilmiştir. Lisans ve isim uygunluğu doğrulanacaktır. Rust çekirdek, TypeScript SDK ve framework adaptörleri önerilir; motor Tauri, SQLite, React, shadcn, STT veya belirli bir embedding sağlayıcısına doğrudan bağımlı olmaz.

```text
qore/
  crates/qore-core/       # graph, resolver, grammar, scoring
  crates/qore-embeddings/  # provider interface, optional ONNX adapter
  crates/qore-runtime/    # validation, execution contracts, lifecycle
  packages/contracts/        # versioned schemas and generated types
  packages/sdk-ts/           # registration and host bridge
  packages/adapter-react/    # hooks, semantic components
  packages/adapter-tauri/    # optional IPC transport
  packages/inspector/        # debugging UI
  examples/react-web/        # independent host
  examples/tauri-desktop/    # independent host
  tests/fixtures/            # Turkish commands, graph and safety cases
```

Bu klasörler mantıksal sınır önerisidir; ilk sürümde gereksiz crate çoğaltılmaz. Host adapter navigasyon, UI state, permissions ve action execution sağlar. Core metin komutu alır ve typed intent/plan üretir; mikrofon ve STT ayrı sağlayıcıdır. Rust native, web için WASM veya TypeScript köprüsü seçenekleri benchmark edilir. Framework bağımsız sözleşme sayesinde ileride Vue/Svelte/native adaptörler yazılabilir. Entegre edilmemiş harici uygulamaların bütün UI'sini otomatik bilmez; OS accessibility adapter ayrı, gelecekteki ve sınırlı bir özelliktir.

### 24.1 Graph ve registry modeli

Navigation Registry kalıcı route ağacı; Component Registry aktif ekranın canlı bileşenleri; Action Registry işlevler ve standart UI işlemleri; Widget Registry taşınabilir bileşen tanımları. Birleşimleri graph: contains, parent, renders, invokes, links_to, instance_of, depends_on kenarları. Route tree korunur; bir widget birden fazla yerde görünebilir. Definition ID kalıcı, instance ID render konumuna özel. Aktif workspace, window, route, modal, focus, selection, locale, navigation history ve izinler context snapshot'ta bulunur.

```json
{
  "id": "fitness.workout.start",
  "kind": "action",
  "moduleId": "fitness",
  "parentId": "fitness.today",
  "labels": {"tr": "Antrenmanı başlat", "en": "Start workout"},
  "aliases": {"tr": ["Spora başla", "Programı başlat"]},
  "description": "Bugünkü antrenman oturumunu başlat",
  "handlerId": "fitness.startWorkout",
  "parameterSchema": {"type": "object"},
  "risk": "low",
  "permissions": ["fitness.write"]
}
```

Route parametreleri, görünürlük, enabled state, risk, onay, undo, handler sözleşmesi ve locale metadata. Dinamik kayıtlar (not, egzersiz, tablo satırı) stable entity ID ile bağlanır; bütün kişisel kayıtları sürekli embedding'e dönüştürmek gerekmez. Aktif liste veya arama sağlayıcısı üzerinden sınırlı aday üretilir. Standart Button/Input/Select/Tabs/Dialog/Checkbox/Slider/Table/Accordion/Card adaptörleri ortak focus/open/select/toggle/setValue/activate işlemlerini kaydeder. İş mantığı için typed handler gerekir. DOM taraması, koordinatla tıklama ve sürekli ekran görüntüsü yok.

### 24.2 Dinamik yaşam döngüsü

Modül kurulumu manifest ve statik route/action/widget tanımlarını atomik olarak kaydeder; etkinleştirme ve izin filtreleri uygulanır. Sayfa mount/unmount canlı component instance ekler/kaldırır; route değişimi context revision artırır. Widget dashboard'a taşınırsa definition ID korunur, instance/location edge güncellenir. Aynı widget iki yerdeyse aktif ve görünür instance tercih edilir. Modül güncelleme/kaldırma ilgili graph ve indeks girdilerini temizler; çakışan ID ve eski handler reddedilir. Workspace değişiminde graph görünümü ve izinler yeniden hesaplanır. Komut yürütmeden önce revision, hedef varlığı ve izin tekrar kontrol edilir; eski snapshot üzerinden yanlış action çalıştırılmaz.

### 24.3 Komut çözümleme

1. STT final transcript veya yazılı komut; dikte/komut modu ayrımı. Türkçe Unicode, büyük/küçük harf, ekler ve kişisel sözlük normalizasyonu; olumsuzluk korunur.
2. Doğrudan komut ve grammar: geri/ileri/ana ekran/üst sayfa/sonraki (tanımlı sıra varsa), aç/göster/seç/değiştir. Route ve action türü ayrımı.
3. Exact alias, lexical/fuzzy arama; açıkça belirtilen modül global kapsamı belirler. Aktif modal/sayfa/selection önceliği belirsiz komutlarda kullanılır.
4. Yetersiz eşleşmede yerel küçük embedding provider. Modül metadata vektörleri kurulumda veya arka planda hesaplanır; query yalnızca bir defa embed edilir. Model/version/locale/content hash ile cache; incremental update, silme ve model değişiminde reindex. Model yoksa lexical fallback.
5. İzinli, etkin ve uygun türde adaylarda cosine similarity + lexical + context + sınırlı geçmiş sinyali. Örnek ağırlıklar 0.60/0.20/0.15/0.05; kalibre edilmemiştir. Eşik ve ilk iki aday farkı gerçek test setiyle belirlenir. Açık hedefi bağlam ağırlığı ezmemeli.
6. Slot filling: tarih, saat, sayı, renk, enum, entity ID. Belirsizse seçenek sun; düşük güvenle işlem yok. Çok adımlı komutlar yalnızca tanımlı grammar ile, her adımda context güncellemesi ve hata halinde durma.
7. Host action executor typed parametreleri, yetkiyi, risk ve onayı kontrol eder; sonuç ve hata döndürür. Mouse/keyboard/palette/macro/automation/future AI aynı action contract'ı kullanır, fare işlemlerinin resolver'dan geçmesi zorunlu değildir.

Örnekler: “renkleri ayarladığım yere git” → settings.themes; “geçmişimi göster” Fitness bağlamında workout.history; “günlüğümü aç ve yeni kayıt oluştur” → navigate + create + focus; “notlarımı silme” → olumsuzluk nedeniyle delete çalışmaz. Mail gönderme, terminal, veri silme, dışa aktarma gibi riskli işlemler embedding skoruyla tek başına yürütülmez. Kullanıcı onayı belirli hedef ve parametrelere bağlanır.

### 24.4 SDK sözleşmesi (taslak)

```ts
interface SemanticHost {
  getContext(): ContextSnapshot;
  navigate(routeId: string, params: unknown): Promise<ActionResult>;
  execute(actionId: string, params: unknown): Promise<ActionResult>;
  authorize(intent: ResolvedIntent): Promise<AuthorizationResult>;
}
interface EmbeddingProvider {
  readonly modelId: string;
  embed(texts: string[]): Promise<Float32Array[]>;
}
// registerModule(manifest), registerComponent(instance), unregister(id)
// updateContext(snapshot), resolve(text), executeResolved(intent)
// subscribeGraphChanges(listener), inspectLastResolution()
```

Bu API örnektir; tipler ve async davranışlar WP-00/01 sırasında kesinleştirilir. Host yetkileri motorun dışındadır; motor izin atlatamaz. SDK sözleşmeleri semver, schema version, capability negotiation, contract test ve migration politikası içerir. Harici host için minimal React örneği ve Tauri örneği; Personal Workspace import etmeden test edilebilmelidir.

### 24.5 Performans, değerlendirme ve güvenlik

384 boyutlu float32 ham vektörler: 1.000 düğüm 1,536 MB, 10.000 düğüm 15,36 MB (ondalık MB); alias başına vektör ve metadata/model belleği eklenir. Küçük graph için brute-force cosine yeterli aday; HNSW ancak ölçüm gerektirirse. E5-small/multilingual MiniLM/diğer Türkçe adaylar ONNX CPU ve quantization ile test edilir. LLM, cloud API veya sürekli ekran taraması yok. Model indirme ayrı Model Manager; ihtiyaç dışında unload veya ayarlanabilir warm cache.

Ölçülmemiş hedefler: direct <5 ms, fuzzy <15 ms, vector scan <10 ms, query embedding <100 ms, resolver toplam <150 ms; STT ve UI render ayrı. p50/p95/p99, cold/warm, RAM ve CPU ölçülür. Türkçe test seti: eş anlam, çekim, hızlı konuşma/STT hatası, açık modül, bağlam, olumsuzluk, belirsizlik, risk, çok adım, kaldırılan modül, widget taşıma, yetkisiz workspace. Top-1/Top-k doğruluk, yanlış execution, clarification oranı, riskli yanlış işlem (kabul testinde sıfır), latency. Eşikler test setine göre belirlenir; ayrı holdout kullanılır.

Semantic Inspector: graph ağacı ve instance konumu, active context, resolver aşaması, aday skorları, izin filtresi, execution sonucu, gecikme, çakışan ID, index version. Hassas metin logları varsayılan kapalı/redacted. Dataset Studio opt-in komut sesleri, raw transcript, verified transcript, intent/target/params, başarı ve düzeltme; kişisel veri arşivine bağlanır, doğrulanmamış etiket ground truth değildir. Komut geçmişi ve eğitim verisi ayrı izinlerdir.

## 25. Revizyon kapıları ve kabul kriterleri

| Kapı | Zorunlu kanıt |
|---|---|
| G0 — Architecture spike | Tauri dinamik paket yükleme ve izolasyon prototipi; bağımsız engine host örneği; ADR ve tehdit modeli |
| G1 — Module lifecycle | İki gerçek ayrı paket, offline queue, imza reddi, dependency conflict, update/uninstall/reinstall ve veri koruma |
| G2 — Semantic graph | Kurulum/kaldırma, route mount/unmount, widget taşıma, iki workspace ve stale intent testleri |
| G3 — Async reliability | Ağ kesintisi, restart, retry, token iptali, duplicate job, disk dolu, resumable transfer ve doğrulama öncesi silmeme |
| G4 — Voice | Türkçe STT ve embedding benchmark, lexical fallback, olumsuzluk ve risk onayı, bağımsız host entegrasyonu |
| G5 — Release | İmzalı core/module katalog, restore/migration, safe mode, performans ve erişilebilirlik |
| G6 — Community | Gerçek izolasyon, kötü niyetli paket testleri, yayıncı doğrulama, revocation ve inceleme süreci |

G0–G4 ilk ürün modülleri genişlemeden önce ilgili altyapı için kapanış kanıtı üretir. G6 tamamlanmadan üçüncü taraf yürütülebilir kodu genel kullanıma açılmaz. Yeni sunucu/kurumsal modüller, mobil ve AI ayrı gelecek iş paketleri olarak kalır. İlk sürümde dinamik resmi modüller ve bağımsız semantik SDK önceliklidir.

## 26. Karar kaydı ve revizyon özeti

- v0.1: kişisel local-first platform, statik modül önerisi, temel route/action ve speech tasarımı.
- v0.2: statik paketleme yerine install-on-demand; GitHub tabanlı resmi/topluluk katalog ve manuel import; dinamik graph; bağımsız Semantic UI Engine SDK; workspace/identity/device; seçici Mail Monitor; Universal Dock; merkezi async job/retry/resource governor; kurumsal ve sunuculu gelecek sınırları.
- Açık teknik kararlar: izolasyon yöntemi, declarative schema kapsamı, paket imza standardı ve anahtar yönetimi, SDK transport/ABI, embedding/STT lisans ve doğruluk, Windows API davranışları, OAuth doğrulaması, katalog dağıtım limitleri, minimum donanım ve ölçülmüş performans. Bunlar yeni araştırma veya test yapılmış sonuçlar değildir.
- Ürün adı, bağımsız engine adı/lisansı, ilk modül seti ve kesin WP sırası henüz kullanıcı tarafından kesinleştirilmedi. Belge uygulama kodu veya tamamlanmış geliştirme kanıtı değildir.


## 27. Personal-first ürün sınırı ve gelecekteki Company Edition

**Kabul edilen kapsam kararı:** İlk sürüm yalnızca Personal. Yerel profil için internet, hesap sunucusu, lisans anahtarı veya şirket backend'i zorunlu değildir. Company ve Join Organization kurulum ekranında Coming soon olarak görünür, seçilemez. Yönetici, personel ve stajyer birer gelecek üyelik/rol kavramıdır; ayrı kişisel hesap türleri değildir. Developer, Student, Minimal kişisel modül presetleridir. Şirket modülleri ilk kurulum paketine dahil edilmez. Kişisel ve şirket workspace sınırları veri modelinde ayrılabilir; ancak kullanılmayan kurumsal servisler ve boş implementasyonlar oluşturulmaz.

Gelecek ürün: çalışan, ekip, stajyer, davet, proje, doküman paylaşımı, onay, rapor ve yönetim paneli. Şirket kendi sunucusunu kurabilir; internet üzerinden yetkilendirilmiş çalışanlar bağlanabilir. Kurum içi registry ve özel modüller desteklenebilir. Şirket yöneticisi kişisel workspace verisine erişemez. Ticari fiyatlandırma, ücretsiz Personal kapsamı ve lisans koşulları henüz kesinleşmemiştir.

## 28. Repository ve dağıtım mimarisi (v0.4)

Üç aktif repository: qne, qore, qne-registry. Gelecekte üç ayrı repository daha: qne-server, qne-enterprise, qne-license-tools. Sonuncusu kesinlikle private; diğerlerinin erişim ve lisans politikası yayın öncesi kararlaştırılır. Company kodu şimdi yazılmaz. Resmi modüller qne monorepo içinde geliştirilir, bağımsız paket olarak yayımlanır. Topluluk modülleri geliştiricilerin kendi repository'lerinde kalır.

| Repository | Sorumluluk | Aşama |
|---|---|---|
| qne | Desktop, Rust core, resmi modüller, Module SDK ve CLI | Aktif |
| qore | Bağımsız Semantic UI Engine, SDK, adaptörler, örnekler | Aktif |
| qne-registry | Resmi/topluluk katalog, şema ve doğrulama | Aktif |
| qne-server | Self-hosted şirket backend | Gelecek |
| qne-enterprise | Ticari şirket modülleri | Gelecek |
| qne-license-tools | Özel lisans üretim araçları | Gelecek, private |

Cargo/pnpm workspaces, bağımsız release artifact, SemVer, SDK uyumluluk matrisi, lockfile, imzalı release, SBOM ve dependency audit. Qore hiçbir Qne iç bileşenine bağımlı değildir. Registry yayımlanabilir katalog/şema ve topluluk modülü kaynaklarını içerir; gizli anahtar veya kişisel veri içermez. Ayrıntılı hedef ağaçlar bölüm 35'tedir. İlk commit'te bütün klasörler açılmaz.

## 29. Future Enterprise Server ve lisanslama

Şimdi uygulanmayacak tasarım adayları: Rust Axum + Tokio + Tower, PostgreSQL/SQLx, Caddy TLS reverse proxy, Docker Compose, kalıcı volume, yedek/restore, healthcheck, sürüm migrasyonu, admin bootstrap ve güvenli secret yönetimi. Keycloak/SSO ve OpenTelemetry ihtiyaç halinde. Redis/Kafka/Kubernetes/mikroservis başlangıç gereksinimi değildir. Şirket kendi registry'sini yönetebilir; imzalı katalog ve modül yetkileri korunur. Sunucu otoritatif RBAC, üyelik, tenant sınırı, audit, oturum iptali ve veri erişimi uygular. HTTPS ve gerekirse WebSocket; offline cache ve sync conflict politikası ayrı tasarım. Docker imajı kendi başına güvenli kurulum garantisi değildir; TLS, firewall, güncelleme, yedek ve yönetici rehberi gerekir.

Lisans: özel üretici aracında asimetrik imza (Ed25519/ed25519-dalek aday), dağıtılan server yalnızca açık doğrulama anahtarı taşır. Lisans payload: license_id, organization_id, edition, max_seats, features, issued_at, expires_at, schema_version, key_id; canonical serialization ve imza doğrulama. Özel anahtar GitHub, Docker image veya istemcide bulunmaz; güvenli anahtar saklama ve rotation gerekir. Lisans doğrulama kimlik doğrulama ve RBAC yerine geçmez. Offline lisans mümkün, ancak anlık iptal, kopyalama, saat manipülasyonu ve değiştirilmiş self-hosted kod karşısında kusursuz yaptırım garanti edilemez. İleride online aktivasyon/yenileme veya imzalı offline lease değerlendirilebilir. Lisans generator ve ticari backend ilk Personal kapsamı dışındadır.

## 30. Dependency Strategy ve açık kaynak adayları

Aşağıdaki seçimler önceki araştırma ve tasarım önerileridir; sürüm, lisans, Windows desteği, supply-chain ve benchmark doğrulaması yapılmadan kesin bağımlılık kabul edilmez. İhtiyaç oldukça ekle; aynı iş için iki kütüphaneyi kalıcı tutma.

| Alan | Adaylar ve amaç |
|---|---|
| Desktop | Tauri 2, React, TypeScript, Vite; Electron/Flutter/Avalonia/Slint/egui/WinUI alternatifleri, şu an Tauri tercih |
| Rust async | Tokio, tokio-util cancellation, Rayon CPU işleri, reqwest HTTP, serde, tracing, thiserror |
| Platform | sysinfo, windows-rs, UUID, semver, Specta tip üretimi |
| Storage | Rusqlite + bounded worker veya SQLx; SQLCipher entegrasyonu ve Windows paketleme spike |
| UI | shadcn/ui, Tailwind, Lucide React, Motion, ElevenLabs UI, TanStack Router/Query/Virtual, Zustand |
| Feature UI | dnd-kit, React Grid Layout, Tiptap, Recharts, React Hook Form, Zod, i18next, date-fns, rrule, cmdk |
| Tauri plugins | updater, notification, global-shortcut, autostart, dialog, deep-link, opener, single-instance, window-state, os, process |
| Semantic | Aho-Corasick, strsim, unicode-normalization; petgraph gerekirse; ort veya FastEmbed; Moka gerekirse |
| Audio | CPAL, Rubato, Hound, sherpa-onnx; Seda/Zipformer adayları, model lisansı ve native uyumluluk testi |
| Sandbox | Wasmtime aday; fuel, epoch interruption, memory limits ve host capability kontrolü; ek runtime maliyeti ölçülür |
| Test/build | pnpm/Cargo workspaces, Vitest, Playwright, cargo-nextest, Criterion, Clippy, Biome, cargo-deny, cargo-audit, sccache, GitHub Actions, Changesets |

Resmi kaynaklar: https://v2.tauri.app/ ; https://tokio.rs/ ; https://github.com/rusqlite/rusqlite ; https://github.com/launchbadge/sqlx ; https://www.sqlite.org/wal.html ; https://www.sqlite.org/fts5.html ; https://wasmtime.dev/ ; https://github.com/Anush008/fastembed-rs ; https://github.com/pykeio/ort ; https://docs.rs/sherpa-onnx/ ; https://github.com/tokio-rs/axum ; https://docs.rs/ed25519-dalek/ . Bu revizyon yeni bir bağımlılık denetimi değildir.

## 31. Performance Engineering

Tek Rust core, tek ana WebView hedefi; ek overlay/izole WebView yalnızca ihtiyaçta. Modül kodu lazy load; UI unmount ve subscription cleanup; JS import cache nedeniyle unmount gerçek bellek boşaltma garantisi değildir. Güvenilir modüllerde ortak React/UI/Motion runtime ve sürüm sözleşmesi. Declarative JSON modüller basit işlerde öncelikli; gelişmiş resmi React modüller; topluluk executable kodu ancak sandbox kapısı sonrası. WASM tek başına UI izolasyonu sağlamaz. Native DLL varsayılan değil.

SQLite: WAL, kısa transaction, bounded write worker, prepared statement, indeks, FTS5, pagination, batch writes, kontrollü checkpoint, snapshot API. Büyük medya dosya deposunda. Rusqlite/SQLx karşılaştırmasında encryption, migration, concurrency, crash recovery, p95 latency ve Windows dağıtım ölçülür. Ağ işleri async; CPU yoğun OCR/inference/hash işleri sınırlı worker pool; UI thread bloklanmaz. Merkezi HTTP client, connection reuse, ETag/cache, backoff ve jitter. Event-driven UI, gereksiz polling yok; batch IPC, throttled progress, virtualized list, thumbnail, transform/opacity. Arka plan servisleri opt-in ve ayrı lifecycle.

Semantic engine: exact alias HashMap, lexical/fuzzy, bağlam ve izin filtresi, embedding fallback. Cache anahtarı graph revision, locale, workspace ve context ile sınırlandırılır; execution öncesi izin ve güncel hedef doğrulanır. Basit adjacency list ve brute-force cosine başlangıç; HNSW yalnızca ölçüm gerektirirse. Multilingual MiniLM-L12-v2 ve e5-small (~118M), e5-base (~278M) aday; quantized ONNX, Türkçe komut holdout, RAM ve gecikme testi. Model boyutu yaklaşık ve runtime RAM ile aynı değildir. STT ve embedding ayrı lazy model lifecycle; CPU öncelikli, GPU zorunlu değil.

| Metrik | Ölçülmemiş hedef |
|---|---|
| Core installer | <20 MB, model ve harici WebView bootstrap/runtime hariç kapsam ayrıca raporlanır |
| Cold / warm startup | <2 s / <1 s |
| Idle CPU | Ortalama <%1; ölçüm koşulları kaydedilir |
| Background / normal RAM | ~100 MB / ~200 MB; bütün process tree |
| Basit route | <100 ms; animasyon süresi ayrı |
| Animasyon | 60 FPS hedef, frame-time p95 |
| Global search | <100 ms |
| Direct / embedding resolver | <5 ms / <150 ms, STT hariç |

Ölçüm: 4/8/16 GB RAM sınıfları, CPU-only ve farklı Windows cihazları, cold/warm, idle 10 dakika, tray, aktif ekran, modül kurulum, model warm/unload, ağ kesintisi ve uzun oturum. p50/p95/p99, peak RAM, CPU, disk/network, frame time, crash ve leak trend. Hedefler donanım ve gerçek ölçümlerle revize edilir. Performans profilleri: Eco (on-demand model, 1 transfer, düşük öncelik, reduced motion), Balanced (zamanlı unload, 2 transfer, adaptive cache), Performance (keep warm, 4 transfer, tam animasyon). Sayılar varsayılan aday; kullanıcı ayarlayabilir. Pil/ölçülü ağ ve accessibility tercihi korunur.

## 32. Açık kaynak ve ticari dağıtım stratejisi

Öneri: Semantic UI Engine, Module SDK ve CLI açık kaynak (MIT/Apache-2.0 aday); Community Registry açık; Personal ücretsiz kullanım seçeneği; Company Server ve enterprise modülleri ticari; License Generator private. Ana uygulamanın kaynak kod lisansı, ücretli özellikler ve fiyatlandırma henüz kararlaştırılmadı. GPL/AGPL, model ağırlıkları, eğitim veri hakları, UI bileşenleri ve dağıtılan native bağımlılıkların lisans koşulları ayrıca denetlenir. SBOM ve attribution yayın kapısıdır. Açık kaynak bağımlılık kullanmak tek başına ticari kullanım izni garantisi değildir.

## 33. v0.3 karar kaydı ve sonraki çalışma

Kabul edilen ürün kararları: Personal-only ilk sürüm; Company/Join Organization Coming soon; kişisel sunucusuz kullanım; gelecekte self-hosted şirket backend'i, Docker dağıtımı, stajyer/çalışan yönetimi ve ticari lisans; mevcut dinamik modül ve bağımsız Semantic UI Engine korunur. Repository ayrımı, kütüphane seçimi, lisans algoritması, performans profilleri, bütçeler ve WP sırası mühendislik önerileridir. İlk adım WP-00 doğrulaması; şirket kodu yazılmaz. Önceki v0.2 kararları korunur, çelişen onboarding ve roadmap bu revizyonla değiştirilmiştir. Henüz repository, prototip, Docker image, lisans generator veya benchmark sonucu yoktur.


## 34. Marka kimliği ve ürün ailesi

- **Qne**: ana modüler kişisel çalışma platformu. Önerilen slogan: Everything. In one place.
- **Qore**: bağımsız, yerel, LLM gerektirmeyen Semantic UI Engine. Önerilen slogan: From intent to action. Qore, core kelimesi çağrışımıyla seçildi. Qne ile aynı marka dilini paylaşır, fakat teknik bağımlılığı yoktur.
- Qne Personal ilk ürün; Qne Company gelecekte. Qne Store ve Qne Studio olası alt marka isimleridir, ayrı ürün veya repo taahhüdü değildir.
- İsim seçimi ürün kararıdır; telaffuz, marka tescili, alan adı, GitHub, npm ve crates.io uygunluğu henüz doğrulanmamıştır. Çakışma halinde yayın öncesi yeniden değerlendirilir. Sloganlar ve görsel kimlik öneridir.

## 35. Kaynak kod organizasyonu

Hedef ağaçlar sorumluluk sınırlarını gösterir; gereksiz boş crate veya paket oluşturulmaz. Domain ve contracts platform bağımsızdır; application services use case'leri yürütür; infrastructure adaptörleri trait/port uygular; Tauri composition root bağımlılıkları bağlar. Döngüsel bağımlılık ve modüller arası internal import yasaktır.

### 35.1 qne

```text
qne/
  apps/desktop/{src,src-tauri}/
  crates/{core,storage,security,identity,events,jobs,scheduler}/
  crates/{module-runtime,package-manager,integrations,speech,assets,platform}/
  packages/{ui,design-system,localization,motion,contracts,module-sdk,semantic-adapter}/
  modules/{personal,productivity,developer,integrations}/
  tools/{module-cli,package-validator,release-tools}/
  tests/ benchmarks/ fixtures/ scripts/ schemas/ docs/
  Cargo.toml  Cargo.lock  pnpm-workspace.yaml  pnpm-lock.yaml
  .github/workflows/
```

### 35.2 qore

```text
qore/
  crates/{qore-core,qore-graph,qore-resolver,qore-context,qore-grammar,qore-embeddings}/
  packages/{contracts,sdk,react,tauri,inspector}/
  bindings/wasm/
  examples/{react-demo,tauri-demo,vanilla-demo}/
  datasets/command-evaluation/
  tests/ benchmarks/ docs/
  Cargo.toml  pnpm-workspace.yaml
  .github/workflows/
```

Mantıksal paket ailesi: qore-core, qore-graph, qore-resolver, qore-context, qore-grammar, qore-embeddings, qore-sdk, qore-react, qore-tauri, qore-wasm, qore-inspector. Bunlar hedef isimlerdir; her biri ayrı crate veya npm paketi olmak zorunda değildir. Başlangıçta graph/resolver/context/grammar tek core crate içinde modül olabilir. STT ve host uygulama bağımlılığı yoktur; text input ve typed resolution contract temel sınırdır. Host izinleri ve execution doğrulaması korunur. Qne olmadan örnek host ve testler çalışmalıdır.

### 35.3 qne-registry

```text
qne-registry/
  catalog/{official,community}/
  publishers/ categories/ schemas/ revocations/ policies/
  validators/ tests/ docs/
  .github/{workflows,ISSUE_TEMPLATE}/
```

Statik katalog GitHub üzerinden dağıtılır. Şema uyumluluğu, yayıncı/paket kimliği, imza/hash, dependency ve minimum core sürümü doğrulanır. Registry CI, qne SDK sözleşmelerinin yayımlanmış sürümüne karşı test edilir. İmzalama anahtarları repository dışında tutulur.

### 35.4 Resmi modül standardı

```text
modules/personal/fitness/
  AGENTS.md  README.md  CHANGELOG.md  manifest.json  package.json
  src/{domain,application,infrastructure,presentation,components}/
  src/{routes,actions,widgets,semantic}/
  migrations/ locales/{tr.json,en.json} assets/ tests/ docs/
```

Küçük modüllerde yapı sadeleştirilebilir. Modül manifesti routes/actions/widgets/permissions/events/settings/migrations ve semantic metadata bildirir. Modüller arası iletişim SDK, versioned contracts ve event bus ile yapılır. Bağımsız paket kurulumu, güncellemesi, kaldırılması ve veri koruma testleri zorunludur.

## 36. Repository dokümantasyonu ve ajan talimatları

Her aktif repository root: README.md (kurulum, kullanım), AGENTS.md (ajan kuralları), CLAUDE.md (Claude Code için AGENTS.md referansı), ROADMAP.md (yerel iş paketleri), ARCHITECTURE.md (sınırlar), CONTRIBUTING.md (PR/test), SECURITY.md (güvenlik), CHANGELOG.md (sürümler), LICENSE (seçim onaylandıktan sonra), .github/CODEOWNERS (sorumlular belirlendikten sonra). Araçların talimat keşif davranışı doğrulanır; CLAUDE.md gerektiğinde açık import/yönlendirme içerir.

```text
docs/
  specifications/{MASTER_SPECIFICATION,PRODUCT,PERFORMANCE,DESIGN_SYSTEM}.md
  architecture/{CORE,MODULE_SYSTEM,SEMANTIC_UI,DATA_MODEL,SECURITY}.md
  adr/ work-packages/ reports/{benchmarks,security,validation}/
```

Qne ana master specification ve çapraz repository roadmap için otoritatif kaynak; Qore ve registry kendi mimari/roadmap dokümanlarını tutar, ortak kararların sürüm/commit referansını kullanır. Aynı içeriğin bağımsız kopyaları güncellik kaybına yol açmamalıdır. Root AGENTS.md genel kurallar; crates/, packages/, modules/, tests/, docs/ ve gerekirse modül düzeyi AGENTS.md yalnızca yerel ek kurallar. ADR'ler bağlam, seçenekler, karar, sonuç ve supersession bilgisi içerir.

## 37. Claude Code ile çoklu repository geliştirme

Claude Code ana koordinatördür; alt ajan sayısını, görev ayrımını ve paralellik düzeyini kendisi seçer. Kullanıcı sabit sayıda ajan veya her repository için zorunlu ayrı ajan istemez. Ana ajan mimari, sözleşme, kapsam, entegrasyon, doğrulama ve raporlama sorumluluğunu taşır. Model seçimi araçta mevcut seçeneklere ve kullanıcı tercihine bağlıdır; belirli model sürümü mimari zorunluluk değildir.

```text
C:/dev/active/qne-platform/   # Git repository olması gerekmez
  qne/                       # ayrı Git repository
  qore/                      # ayrı Git repository
  qne-registry/              # ayrı Git repository
  worktrees/                 # gerektiğinde ayrı branch çalışma alanları
```

Claude Code üst klasörden çalıştırılabilir; üç repo için erişim ve talimat keşfi doğrulanır. Üst klasör için kısa koordinasyon talimatı önerilir; repo içi AGENTS.md/CLAUDE.md yerel otoritedir. Git komutları doğru repo kökünde çalıştırılır. Ayrı branch/worktree kullanılır; aynı dosyaya eşzamanlı yazılmaz. Kullanıcı değişiklikleri korunur; destructive reset/force push veya izinsiz yayın yapılmaz.

İş akışı: baseline commit ve mevcut durum tespiti → WP scope/acceptance/dependency planı → ortak API/schema sözleşmelerinin kararlaştırılması → bağımsız görevlerin alt ajanlara dağıtılması → ayrı branch/worktree → test ve kanıt → bağımsız review → çapraz repo integration → CI → yetkili merge/release → kapanış raporu. Ana ajan sözleşme değişikliklerini koordine eder. Repo bazında PR açılır; çapraz repo PR bağımlılıkları, beklenen commit/sürüm ve merge sırası açıkça yazılır. Yerel geliştirmede path/workspace override kullanılabilir, release build yayımlanmış veya immutable pin'lenmiş bağımlılık kullanır. Contract tests producer/consumer uyumluluğunu doğrular; tek repo yeşil olması tüm sistemin kabulü değildir.

Her WP: amaç, kapsam/kapsam dışı, baseline, bağımlılıklar, sahiplik, acceptance criteria, test/security/performance planı, rollback/migration etkisi, PR ve CI kanıtı, açık riskler ve kapanış kararı. Küçük işler tek ajan; bağımsız Rust/UI/Qore/registry/test işleri paralel; ortak sözleşme değişiklikleri ve entegrasyon merkezi koordinasyonla. Bir WP kapanmadan bağımsız diğer WP başlayabilir, bağımlı görevler doğrulanmamış sözleşme üzerine kurulmaz. WP-00 önce teknik riskleri doğrular; gerçek ürün modülleri ancak ilgili runtime kapıları geçince başlar.

## 38. v0.4 karar kaydı

Seçilen isimler Qne ve Qore; üç aktif repository ve gelecekte üç ek repository; resmi modüller monorepo, bağımsız dağıtım; Claude Code çoklu repo koordinasyonu ve dinamik alt ajan yönetimi. Bölüm 17 ve 28 güncel roadmap ve repo kararlarıdır; önceki tarihsel kayıtlar bunları geçersiz kılmaz. Kaynak ağaçları, paket bölünmesi, sloganlar ve ayrıntılı CI/branch kuralları uygulanacak mühendislik taslağıdır; WP-00 doğrulamasıyla sadeleştirilebilir. Marka/paket uygunluğu, lisanslar, platform desteği ve performans henüz doğrulanmamıştır. Repository oluşturulmadı, kod yazılmadı, benchmark yapılmadı. Önceki v0.3 dosyası değiştirilmedi.


## 39. Qne Store — sunucusuz modül mağazası

Qne Store merkezi, kaldırılamayan sistem arayüzüdür. Discover, Installed, Updates, Official, Community, kategoriler, arama, filtreleme ve öne çıkan modüller sunar. Installed ve Updates aynı Module Manager servislerini kullanır; ikinci bir kurulum durumu kaynağı oluşturulmaz. Kullanıcı internet olmadan kurulu modülleri yönetebilir ve önceden önbelleğe alınmış kataloğu inceleyebilir. İlk sürümde resmi güvenilir paketler; topluluk paketlerinin çalıştırılması izolasyon ve güvenlik kapılarına bağlıdır.

### 39.1 Katalog ve yenileme

- Merkezi CI, geliştiricinin gönderdiği kaynak koddan değişmez sürüm paketleri üretir ve GitHub üzerinden dağıtır. qne-registry onaylı kayıtları, yayıncıları, sürümleri, iptalleri ve uyumluluk bilgilerini statik katalog olarak GitHub Pages üzerinden dağıtır. İstemci tüm GitHub repository'lerini taramaz.
- Registry CI doğrulanmış release metadata, paket URL, hash, imza ve listing bilgilerini birleştirir. Yeni modül veya sürüm registry PR ve doğrulama sonrasında görünür. Sonraki aşamada planlı release keşfi/otomatik PR olabilir; onaysız release doğrudan güvenilir kataloğa alınmaz.
- Açılışta son doğrulanmış katalog hızlıca gösterilir, arka planda yenilenir. Manuel Refresh yeni modül ve sürümleri kontrol eder; ETag/If-None-Match veya uygun HTTP cache mekanizmaları kullanılır. 304 durumunda mevcut katalog korunur. Başarılı yenileme zamanı gösterilir; hata başarılı senkronizasyon sayılmaz.
- Katalog şema, güvenilir imza ve sürüm doğrulamasından sonra atomik değiştirilir. Bozuk veya eskiye döndürülmüş katalog son güvenilir kopyayı ezmez. İptal bilgisinin güncelliği çevrimdışıyken garanti edilemez; riskli kurulumlar güven politikasına göre engellenir.
- Arama ve filtreler yerel katalogda çalışır. Görseller lazy-load, boyut sınırlı disk cache ve placeholder kullanır. Katalog ve görsel cache kullanıcı verilerinden ayrıdır.

### 39.2 Bağlantı ve kullanıcı deneyimi

Connectivity Manager genel ağ erişimi ile registry/GitHub erişimini ayrı izler. Online, offline, reconnecting, limited connectivity, service unavailable, rate limited, authentication required ve catalog invalid durumları ayrıştırılır. İlk yükleme, cached content, refreshing, empty/no cache ve error durumları bağımsız UI state olarak modellenir. İnternet var olması GitHub erişilebilir demek değildir.

- İlk yüklemede Skeleton; cache varsa içerik korunarak küçük Spinner/Refresh göstergesi; bağlantı kesildiğinde Alert ve son başarılı yenileme zamanı; cache yoksa Empty ve Retry. Görsel hatasında placeholder, kurulumda Progress, sonuçta Sonner toast, izin ve silme onayında Alert Dialog. Card, Tabs, Carousel, Command, Select ve Tooltip ortak shadcn tasarım sistemiyle kullanılır.
- Manuel yenileme devam ederken yinelenen istekler birleştirilir; timeout, iptal, backoff/jitter ve Retry-After uygulanır. UI donmaz, kurulu modüller çalışmaya devam eder. Ağ geri geldiğinde kontrollü yenileme yapılır. Bağlantı durumu ve ilerleme erişilebilir metinle de ifade edilir; yalnızca renge dayanılmaz.
- Offline iken uzak indirme gerektiren işlemler devre dışı veya açıkça beklemede gösterilir; önceden doğrulanmış yerel paketler güven politikası izin veriyorsa kurulabilir.

### 39.3 Modül detayları

İkon, başlık, kısa/uzun açıklama, kategori, etiketler, ekran görüntüleri, banner, yayıncı adı ve GitHub profili, kaynak kodu, issue bağlantısı, lisans, sürüm, changelog, paket boyutu, desteklenen platform ve minimum Qne/SDK sürümü, bağımlılıklar, izinler, veri saklama davranışı ve Qore yetenekleri (voice, actions, search, widgets, automation) gösterilir. Official/Community ve doğrulanmış yayıncı bilgisi güvenilir registry kaydından gelir; geliştiricinin kendi beyanı doğrulanmış rozet oluşturamaz. GitHub stars/download sayıları kullanıcı puanı veya aktif kullanıcı sayısı değildir. Favoriler, koleksiyonlar, öneriler, beta kanalları, Developer Studio sonraki aşama; değerlendirmeler ve ücretli paketler geleceğe ayrılır.

## 40. Developer Publishing ve mağaza içerik standardı

Her resmi veya topluluk modülü aşağıdaki mağaza sunum dosyalarını sağlar. Runtime manifest teknik sözleşme, listing ise sunum metadata kaynağıdır.

```text
module/
  manifest.json
  README.md
  LICENSE
  CHANGELOG.md
  store/
    listing.json
    icon.png
    thumbnail.webp
    banner.webp
    screenshots/01-overview.webp
    descriptions/en.md
    descriptions/tr.md
  src/ locales/ migrations/ tests/
```

Önerilen başlangıç görsel sözleşmesi (WP doğrulamasıyla kesinleşir): icon PNG 512x512 zorunlu; thumbnail WebP 640x360 zorunlu; banner WebP 1600x600 isteğe bağlı; screenshot WebP 1280x720 isteğe bağlı; gelecekte mobil screenshot 720x1280. En fazla 8 ekran görüntüsü; dosya boyutu ve decode pixel limitleri validator ile uygulanır. Öneri ikon 512 KiB, thumbnail 256 KiB, banner/screenshot 1 MiB ayrı ayrı. Görseller sürüme/commit'e sabitlenir, liste ekranı yalnızca küçük görselleri yükler. Eksik opsiyonel görseller arayüzü bozmaz.

```json
{
  "schemaVersion": 1,
  "moduleId": "official.fitness",
  "displayName": "Fitness",
  "publisher": "qne-official",
  "category": "health-fitness",
  "tags": ["fitness", "workout"],
  "defaultLocale": "en",
  "locales": ["en", "tr"],
  "assets": {
    "icon": "store/icon.png",
    "thumbnail": "store/thumbnail.webp",
    "screenshots": ["store/screenshots/01-overview.webp"]
  },
  "descriptions": {"en": "store/descriptions/en.md", "tr": "store/descriptions/tr.md"},
  "links": {"repository": "https://github.com/example/fitness", "issues": "https://github.com/example/fitness/issues"}
}
```

Örnek şema nihai API değildir. Listing validator şema, locale fallback, dosya yolları, format, boyut, çözünürlük, izin beyanları ve link güvenliğini doğrular. Markdown güvenli renderer ile gösterilir; raw HTML/JS, aktif SVG, path traversal ve izinsiz uzak kaynaklar engellenir. Paket sürümü, hash, imza, boyut ve uyumluluk doğrulanmış release manifestinden alınır.

Yayın akışı: Module CLI scaffold → SDK ile geliştirme/test → listing ve görseller → kaynak kod PR → otomatik doğrulama ve insan güvenlik incelemesi → merge → merkezi CI build/sign/release → katalog yayınlama (bölüm 46). Yeni sürüm de aynı güven zincirinden geçer. İleride Developer Studio GitHub OAuth ile form, görsel sürükle-bırak, doğrulama ve PR oluşturma sağlayabilir. Özel imza anahtarları repository veya istemciye konulmaz.

## 41. Qne Module Manager — yerel modül yönetimi

Module Manager kaldırılamayan merkezi sistem bileşenidir; Settings ve Store Installed/Updates sekmelerinden aynı servise erişilir. Store keşif, Module Manager kullanıcı yönetimi, Package Manager teknik paket işlemleri, Module Runtime yürütme, Model Manager ise STT/embedding ağırlıklarının yönetiminden sorumludur. Kurulu modül envanteri yerel otoritatif kaynaktır ve internet olmadan okunur.

- Kurulu modül listesi: ikon, isim, yayıncı, kurulu sürüm, varsa uyumlu güncelleme, etkinlik durumu, kaynak, kurulum/güncelleme tarihi, paket boyutu ve kullanıcı verisi boyutu ayrı. Toplam kurulu/aktif/devre dışı sayıları; arama, kategori, enabled/disabled/update filtreleri.
- Detay: izinler, bağımlılıklar, uyumluluk, changelog, disk kullanımı, hata/diagnostics, güncelleme ve kurulum geçmişi. İşlemler: enable, disable, hide/show, update, update all, repair/reinstall, export data, uninstall, uninstall and delete data.
- Hide yalnızca launcher görünürlüğünü değiştirir; modül çalışmaya devam edebilir. Disable paket/veriyi korur, aktif UI, arka plan işleri, event subscriptions, Qore action/route hedefleri ve entegrasyonları durdurur veya güvenli biçimde askıya alır. Enable izin/uyumluluk/bağımlılık kontrolünden sonra kayıtları geri getirir.
- Uninstall paket dosyalarını ve runtime kayıtlarını kaldırır, kullanıcı verisini varsayılan olarak korur. Uninstall and delete data ayrı, açık ve geri dönüşü olmayan işlem olarak onaylanır; bağımlılık ve ortak varlık etkisi gösterilir. Kaldırılmış fakat verisi korunan modüller ayrı retained-data görünümünde listelenebilir.
- Durumlar tek enum içine sıkıştırılmaz: installation (not installed, installed, staging, removing, failed), activation (enabled, disabled), visibility (visible, hidden), health (healthy, corrupted, incompatible, missing dependency, revoked), update (unknown, current, available, blocked), job (queued, downloading, paused, verifying, migrating, activating, failed). UI bunlardan anlamlı etiketler türetir. Offline durumda update unknown/stale olabilir; current iddiası yapılmaz.
- Qore graph, widget registry, search providers, automation triggers/actions ve shortcuts lifecycle olaylarıyla tutarlı güncellenir. Devre dışı/kaldırılmış modül aksiyonu yürütülemez; saklanan dashboard/automation referansları unavailable olarak gösterilir. İzin değişikliği runtime seviyesinde uygulanır.

## 42. Bağımsız modül güncelleme ve güvenli lifecycle

Modül geliştiricisi yeni SemVer sürümünün kaynak kodunu PR ile gönderebilir; merkezi CI doğrulama ve yayınlama sonrası kullanıcı Qne çekirdeğini yeniden kurmadan modülünü güncelleyebilir. Core updater ile module updater ayrı sürüm ve güven zincirlerine sahiptir. Qne/SDK/platform ve dependency constraints birlikte çözülür; en yeni sürüm her zaman kurulabilir sürüm değildir. Stable varsayılan, prerelease opt-in gelecekte. Kullanıcı kurulu ve hedef sürümü, changelog, boyut, izin farkı ve uyumluluğu görür.

### 42.1 Güncelleme akışı

Resolve compatible version/dependencies → plan → permission diff/approval → persistent download job → verify signature/hash/size → safe extract to staging → quiesce affected runtime → consistent data backup/checkpoint → migrations → atomic activation/registry update → health check → cleanup. İndirme sırasında mevcut sürüm kullanılabilir; migration/activation sırasında ilgili modül kontrollü bakım durumuna geçer. İmza ve checksum doğrulanmadan kod çalıştırılmaz. Archive traversal, symlink escape, decompression bomb ve disk alanı kontrolleri yapılır.

Async Job Engine ilerleme, pause/resume/cancel, retry ve Activity Center olaylarını sağlar. HTTP Range ve sabit artifact kimliği destekleniyorsa kaldığı yerden devam; değilse güvenli yeniden indirme. İndirme tamamlanması kurulum tamamlanması değildir. Uygulama kapanması veya ağ kaybında kalıcı job state ve staging kurtarma kullanılır. Migration başladıktan sonra iptal yalnızca güvenli checkpoint'te yapılır. Aynı modül için çakışan update/install/remove işlemleri serialize edilir.

Başarısız indirme/doğrulama mevcut sürümü değiştirmez. Aktivasyon/migration hatasında eski paket ve uyumlu veri snapshot'ı birlikte geri yüklenir veya güvenli recovery mode açılır. Eski kodu yeni ve uyumsuz şemaya körlemesine bağlama yasaktır. Crash recovery, journal/transaction ve idempotent adımlarla doğrulanır. Geri dönüş imkânı olmayan migration açıkça işaretlenir ve gerekli onay/backup alınır. Revoked paketler güven politikasına göre karantinaya alınır; kullanıcı verileri sessizce silinmez.

Update All bağımlılık sırasına göre planlanır, bağımsız indirmeler sınırlı paralel yürütülür; her modülün sonucu ayrı raporlanır. Yeni izin veya riskli migration içeren paketler toplu otomatik onaya dahil edilmez. Repair güvenilir aynı sürüm paketini tekrar doğrular ve kullanıcı verisini korur. Sürüm düşürme varsayılan olarak kapalı; uyumlu veri kurtarma ile ayrı işlem olabilir.

### 42.2 Store ve update tercihleri

Merkezi Settings > Store: automatic catalog refresh, check for module updates, automatic compatible updates, image cache, community visibility, manual package installation. Önerilen varsayılan: katalog ve güncelleme kontrolü açık, 6 saat aralık (1/6/12/24 saat veya manuel), otomatik kurulum kapalı, görsel cache açık, manuel dış paket kurulumu kapalı. Community görünürlüğü güvenlik kapısına bağlıdır. Otomatik güncelleme seçilse bile izin genişlemesi, uyumsuzluk ve riskli migration kullanıcı onayı gerektirir. Ayarlar global scheduler/resource governor ile çalışır; metered bağlantı, batarya ve offline durumuna saygı gösterir. Yeni sürüm bildirimleri tekilleştirilir, son kontrol zamanı ve hata nedeni görünür.

## 43. Servis sahipliği, kabul kriterleri ve v0.5 karar kaydı

qne: Registry Client, Catalog Cache, Store Search, Store Asset Manager, Store Preferences, Module Manager UI, Package Trust Manager, Update Resolver ve mevcut Package Manager/Runtime/Job Engine entegrasyonu. qne-registry: Publisher Registry, listing/schema validator, catalog generation, release verification, revocations ve statik dağıtım. qore: lifecycle ile graph/action registration ve invalidation sözleşmeleri; mağaza veya GitHub bağımlılığı yok. Bunlar sorumluluk sınırlarıdır, zorunlu ayrı crate/process değildir. Yeni repository açılmaz.

WP-00/03: katalog/paket doğrulama, offline cache, iki örnek modülün bağımsız sürüm güncellemesi, dependency/permission ve migration recovery prototipi. WP-05: Store ve Module Manager UX, onboarding ile seçili modül kurulumu. WP-09: hata enjeksiyonu, güvenlik, performans ve release doğrulaması. Mevcut roadmap korunur, bu kabul kriterleri ilgili WP'lere eklenir.

Kabul testleri: ilk açılış offline/cache yok; cached offline; ağ var GitHub yok; yenileme 304/yeni katalog/bozuk katalog; rate limit ve reconnect; yeni release registry sonrası görünür; uyumsuz sürüm engellenir; eski sürüm indirme sırasında çalışır; hash/imza hatası aktivasyonu engeller; indirme kesintisi ve restart recovery; migration/activation crash rollback; izin genişlemesi onayı; update all kısmi başarısızlık; hide/disable/uninstall ayrımı; veri koruyarak reinstall; Qore stale action engeli; güvenli görsel/Markdown rendering; klavye/ekran okuyucu/reduced motion; TR/EN fallback; cache boyut sınırı. Performans ve güvenlik sonuçları ölçülmeden kabul edilmiş sayılmaz.

v0.5 kararları: GitHub tabanlı sunucusuz mağaza, manuel/otomatik katalog yenileme, bağlantı ve yüklenme UX, geliştirici listing/görsel standardı, modül detay sayfası, yerel Module Manager, bağımsız modül güncellemeleri ve güvenli lifecycle. Görsel boyut limitleri, varsayılan yenileme aralığı ve ayrıntılı şemalar mühendislik önerileridir; uygulama öncesi doğrulanır. Önceki v0.4 dosyası korunmuştur. Henüz repository, kod, gerçek mağaza veya benchmark oluşturulmamıştır.


## 44. Developer Studio ve AI destekli modül geliştirme

Qne Store ve Module Manager üzerinden Create Module / Developer Studio erişimi sunulur. Geliştirme araçları isteğe bağlı kurulabilir; mağaza ve temel runtime bunlara bağımlı olmaz. Kullanıcı GitHub hesabı veya mağaza onayı olmadan kendi modülünü geliştirebilir, test edebilir ve yerel olarak kullanabilir. Geliştirme, yerel kurulum ve kamuya yayınlama ayrı akışlardır.

- Create Module, Build with AI, Import Project, Local Modules, Test & Validate, Export Module, Submit to Store; SDK dokümantasyonu, Qore entegrasyon rehberi, örnekler ve yayın politikası.
- AI Prompt Generator: isim, ayrıntılı kullanıcı gereksinimi, hedef ajan (Claude Code/Codex/Antigravity/diğer), şablon, yetenekler (storage, widgets, Qore, notifications, automation, search). Kurulu SDK sürümü, gerçek API sözleşmeleri, manifest şeması, AGENTS.md, test ve çalışma komutları otomatik eklenir. Prompt önizlenebilir, düzenlenebilir, kopyalanabilir; LLM veya API anahtarı zorunlu değildir. Kullanıcı açıklaması talimatlardan ayrı sınırlandırılır; sırlar ve kişisel veriler varsayılan olarak dahil edilmez. Ajan yayınlama veya PR gönderme öncesi açık onay ister.
- Şablonlar: Blank, Dashboard, Tracker, Data Manager, Integration, Widget, Automation, Editor. Scaffold ortak UI tokenları, TR/EN, manifest, listing, migrations, tests, README, AGENTS.md ve CLAUDE.md üretir; gereksiz bağımlılıklar eklenmez.
- CLI adayları: `qne module create <name>`, `dev`, `validate`, `test`, `build`, `pack`, `install <path>`, `publish --prepare`. Build/pack yerel test ve isteğe bağlı export içindir; mağazaya katkı için geliştiricinin bunları manuel çalıştırması şart değildir. Komutlar henüz uygulanmadı.
- Development Host: seçilen proje klasörü, izole test profili/veritabanı, örnek veri, kontrollü hot reload, manifest/izin/migration değişiminde yeniden yükleme, Qore Inspector, loglar ve doğrulama raporu. Gerçek profil verisi ve kimlik bilgileri varsayılan olarak erişilemez. Developer Mode güvenlik sınırlarını kaldırmaz.
- Local install: yerel kaynak geliştirme modu veya doğrulanmış yerel dağıtım arşivi (geçici `.wmod` formatı). Export/import mağaza dışı paylaşım için isteğe bağlıdır. Kullanıcı açıkça harici kurulum izni verir; imzasız paket güvenilir mağaza paketi gibi gösterilmez. Offline kullanım önceden gerekli bağımlılıklar mevcutsa mümkündür.

## 45. GitHub katkı modeli ve geliştirici kimliği

Public qne-registry repository'sine katkı için collaborator veya organizasyon üyeliği gerekmez. Geliştirici fork oluşturur, kendi branch'ine kaynak kodu push eder ve upstream main'e PR açar. Doğrudan main yazma yetkisi verilmez. Contributor katkı sağlayan kişi, collaborator erişim yetkisi verilmiş kişi, maintainer inceleme/yönetim sorumlusudur. PR açılması otomatik kabul anlamına gelmez.

Publisher kaydı: sabit publisherId, GitHub numeric user ID, güncel username, displayName, bio, isteğe bağlı website, avatar (GitHub veya doğrulanmış özel görsel). GitHub kimliği PR sahibiyle veya yetkili yayıncı ekibiyle eşleştirilir; kullanıcı adı değişimi sahiplik değişimi sayılmaz. Yayıncı taklidi ve başka modülün sürümünü değiştirme engellenir. Profil sayfası yayınlanan modülleri, son yayın tarihini, GitHub bağlantısını ve avatarı gösterir. Official etiketi yalnızca Qne yetkili yayıncısına aittir; community incelemesi güvenlik garantisi değildir.

İlk aşamada kopyalanabilir adımlar ve manuel fork/PR yeterlidir. Sonraki aşamada GitHub OAuth veya uygun GitHub CLI entegrasyonu ile fork, branch, commit, PR ve durum takibi otomatikleştirilebilir. En az yetki, sistem tarayıcısı, güvenli credential store ve dış yazma öncesi onay zorunludur. Kendi sunucumuz gerekmez; GitHub limitleri ve OAuth uygunluğu doğrulanır.

## 46. Source-first Module Publishing (önceki manuel release yaklaşımının yerine geçer)

Geliştirici kaynak kodunu ve listing varlıklarını gönderir. EXE, manuel bundle, imzalı paket veya GitHub Release hazırlaması zorunlu değildir. React/TSX/TypeScript üretim WebView'ında ham kaynak olarak çalıştırılmaz; merkezi CI bunları uygun JavaScript/CSS ve statik varlıklara dönüştürür. Declarative modüller yalnızca doğrulama ve paketleme gerektirebilir. Kullanıcı bilgisayarında Node.js/Rust/derleyici zorunlu değildir.

### 46.1 Kaynak sahipliği ve repository düzeni

```text
qne-registry/
  modules/
    official/                 # qne repo kaynaklarından üretilen yayın kayıtları
    community/<publisher>/<module>/  # doğrudan katkı kaynakları
  publishers/
  catalog/
  schemas/
  validators/
  policies/
  revocations/
  scripts/
  tests/
  .github/workflows/
```

Resmi modüllerin kaynak otoritesi qne monorepo; registry'ye elle kopyalanmaz. Community doğrudan kaynak PR ilk tercih; büyük bağımsız projeler için external repository yöntemi ileride desteklenebilir, immutable commit ve kaynak digest zorunludur. Her modülde manifest.json, package.json (gerektiğinde), lockfile, README, CHANGELOG, LICENSE, src/, migrations/, locales/, store/listing.json ve görseller, tests/ bulunur. Kaynak ve dağıtım artifact'i ayrıdır; katalog yalnızca doğrulanmış dağıtım sürümünü gösterir.

### 46.2 CI ve güvenilir yayın zinciri

1. Fork PR: değişen modül ve yayıncı sahipliği tespiti; şema, SDK, SemVer, izin, görsel, lisans, dependency audit, typecheck, test, build ve izolasyon kontrolleri. Kaynak kodu ve build scriptleri güvenilmeyen girdidir.
2. PR CI: secrets yok, token salt okunur, geçici izole runner, kaynak/zaman limitleri, kontrollü bağımlılık ve ağ erişimi. PR kodunu ayrıcalıklı `pull_request_target` bağlamında çalıştırma; cache poisoning ve artifact substitution engellenir. İnsan incelemesi ve branch protection ilk sürümde zorunlu.
3. Merge sonrası: onaylanmış immutable commit ve pin'lenmiş toolchain/lockfile ile kontrollü build. SBOM, provenance, digest, boyut, uyumluluk ve izin metadata üretimi. Build ile imzalama yetkileri ayrılır; imza anahtarı güvenilmeyen kod çalıştıran runner'a verilmez.
4. Dağıtım: imzalı değişmez sürüm artifact'i GitHub Releases veya uygun kalıcı statik dağıtım alanında yayınlanır; geçici Actions artifact'i kalıcı mağaza kaynağı değildir. Paket arşivi geçici `.wmod` veya eşdeğer doğrulanmış dosya kümesi olabilir.
5. Katalog: yalnızca tüm artifact'ler erişilebilir ve doğrulanmışsa atomik güncellenir; GitHub Pages statik katalog, imza ve revocation bilgileri yayınlanır. Başarısız build mevcut katalog/sürümü bozmaz. Aynı sürüm farklı içerikle üzerine yazılmaz.

Yeni sürüm için geliştirici kaynak ve changelog değişikliği ile PR açar; aynı güven zinciri çalışır. İleride düşük riskli güvenilir yayıncı güncellemelerinde otomatik kabul değerlendirilebilir; yeni izinler, sahiplik ve riskli değişiklikler inceleme gerektirir. CI yeşil olması tek başına güvenlik kanıtı değildir. Runtime izolasyonu zorunludur.

## 47. Store keşif, kurulum ve dinamik aktivasyon

Katalog `firstPublishedAt`, `updatedAt`, immutable source revision, release version ve publisher kimliğini taşır. Recently Added / Recently Updated filtreleri; New etiketi ilk yayından itibaren önerilen 7 gün; son ziyaret sonrası yeni modüller yerel olarak hesaplanabilir. Yeni sürüm ile yeni modül birbirine karıştırılmaz. Manuel Refresh ve mevcut 6 saatlik ayarlanabilir scheduler aynı Registry Client'ı kullanır; ETag, cache, offline durum ve retry kuralları korunur. Geliştirici avatarları ve görseller lazy-load/cache edilir.

Install: uyumlu artifact seç → indir → imza/hash/izin doğrula → staging → migration ve atomik kayıt → health check → aktivasyon. Kullanıcıya indirme, doğrulama, kurulum ve hazır durumları ayrı gösterilir. Qore route/action, widget, search ve automation kayıtları lifecycle ile güncellenir. Hedef: normal frontend modülü anında etkinleşsin; güncellemede yalnız ilgili runtime yeniden yüklensin. Güvenli unload/hot activation mümkün değilse kontrollü Qne restart ve restart-required durumu kullanılır; çekirdek güncellemesi ayrı süreçtir. Başarısız aktivasyonda önceki sürüm ve veri kurtarma kuralları bölüm 42 ile aynıdır.

## 48. Roadmap, sorumluluklar ve v0.6 kabul kriterleri

qne: Developer Studio, AI Prompt Generator, CLI, templates, Development Host, local import/export, Store/Module Manager, runtime. qore: bağımsız SDK/Inspector ve lifecycle sözleşmeleri. qne-registry: community kaynakları, publisher kayıtları, PR politikası, doğrulama/build/sign/publish pipeline ve katalog. Üç aktif repository planı korunur.

WP-00/03: iki örnek modülle kaynak PR'dan imzalı dağıtıma, offline kurulum ve izolasyon prototipi. WP-04: Qore dinamik kayıt/iptal. WP-05: mağaza, Developer Studio girişleri, New/Updated ve publisher UX. İlk geliştirici araçları: scaffold, prompt, CLI, izole test, yerel import/export, manuel PR. Gelişmiş OAuth ve otomatik PR sihirbazı daha sonra. WP-09: güvenlik ve release doğrulaması.

Kabul: collaborator olmayan geliştirici fork/PR gönderebilir; yanlış yayıncı/manifest/izin/SDK ve kötü amaçlı build engellenir; PR secrets erişemez; başarısız build katalog değiştirmez; onaylı kaynak immutable artifact ve katalog üretir; aynı sürüm üzerine yazılmaz; yeni modül ve güncelleme doğru etiketlenir; offline cache çalışır; yerel modül GitHub olmadan test/kurulum yapabilir; test profili gerçek veriye erişemez; prompt gerçek SDK sürümünü kullanır; hot activation veya güvenli restart ve rollback doğrulanır.

v0.6 kararı: source-first yayınlama, geliştiriciye manuel paket/release zorunluluğu yok, merkezi CI/CD, AI destekli modül geliştirme, yerel kullanım ve isteğe bağlı mağaza yayını, geliştirici profilleri. Önceki manuel release ifadeleri bu karar ile geçersizdir. CLI isimleri, 7 günlük New süresi, artifact formatı, OAuth, sandbox ve hot activation teknik doğrulama bekler. Henüz kodlama veya benchmark yapılmadı. v0.5 dosyası korunmuştur.


## 49. Profesyonel platformlardan uyarlanan mimari ilkeler

Codex: manifest, yerel geliştirme, AI destekli scaffold ve alternatif katalog kaynakları; VS Code: activation events, contribution points ve extension host; Obsidian: yerel öncelikli topluluk eklentileri; Apple: progressive disclosure ve tutarlı arayüz. Bunlar tasarım referanslarıdır; Qne'un source-first merkezi CI modeli bu ürünlerin birebir kopyası değildir. Önceki araştırma konuşmasındaki spesifik güncel ürün iddiaları bu revizyonda yeniden doğrulanmamıştır. Uygulama öncesinde resmi belgelerden API ve sürüm doğrulaması yapılır.

Referans başlangıç noktaları: https://developers.openai.com/codex/ ; https://code.visualstudio.com/api/references/activation-events ; https://code.visualstudio.com/api/references/contribution-points ; https://docs.obsidian.md/Plugins/Releasing/Submit+your+plugin ; https://developer.apple.com/design/human-interface-guidelines/ .

## 50. Lazy Activation ve Module Lifecycle

Kurulu olmak çalışıyor olmak değildir. Hafif manifest ve kayıtlar başlangıçta okunur; frontend ve çalışma kodu yalnızca ihtiyaç halinde yüklenir. Örnek activationEvents: onRoute:fitness, onAction:fitness.startWorkout, onWidget:fitness.weeklyProgress. Scheduler, açıkça izinli arka plan olayları ve entegrasyonlar da tetikleyebilir. OCR ve speech isteğe bağlı; GitHub senkronizasyonu zamanlanmış iş olarak çalışır. Qore aktif olmayan ancak etkin ve izinli modüllerin deklaratif aksiyonlarını keşfedebilir; yürütme öncesi runtime aktivasyonu ve izin kontrolü yapılır.

Lifecycle: discovered → installed → registered/inactive → activating → active → suspended/unloaded; failed, disabled, incompatible ve restart-required ayrı durumlar. Geçişler idempotent, eşzamanlı aktivasyon tekilleştirilmiş, timeout ve cancellation destekli olmalı. Modül kapatıldığında abonelikler, timer, iş kuyruğu ve Qore kayıtları ilgili politikaya göre temizlenir. Açık kullanıcı işlemi veya gerekli arka plan görevi varken güvenli olmayan unload yapılmaz. Hata izolasyonu, yeniden yükleme, safe mode ve rollback desteklenir. JS import cache ve ortak WebView bellek sınırları nedeniyle gerçek unload ve modül başına RAM ölçümü garanti değildir; WP-00/03 prototipinde ölçülür. Güvenilmeyen kod aynı ayrıcalıklı React bağlamında çalıştırılmaz.

## 51. Contribution Points ve merkezi UI sözleşmesi

Manifest contributes alanı routes, actions, widgets, settings, searchProviders, automationTriggers, semanticCommands ve quickActions gibi tipli kayıtlar taşır. Host bunları şema, sahiplik, izin, çakışma ve uyumluluk açısından doğrular. Modüller global kabuğa rastgele DOM, menü, buton veya CSS enjekte edemez. Global arama, bildirim, dock, widget ve ayar yerleşimleri host kontrolündedir. Kurulum otomatik olarak dock/dashboard sabitlemesi yapmaz; kullanıcı seçer. Modül içi navigasyon kendi kapsamıyla sınırlıdır. Qore kayıtları aynı contribution sözleşmesinden beslenir; devre dışı veya yetkisiz hedefler yürütülemez. SDK sürümleme, namespace, kaldırma ve kayıt iptali test edilir.

## 52. Qne Personal — sade arayüz ve Progressive Disclosure

Bağlayıcı ürün ilkesi: çok sayıda modül veya servis, çok sayıda sürekli görünür kontrol anlamına gelmez. Personal ilk ürün; Company özellikleri ilk sürüm kapsamına alınmaz. Simple on the surface, powerful underneath.

- Global kabuk: ana ekran, arama, bildirimler, ayarlara erişim; büyük kalıcı global sidebar yok. Dock kullanıcı tarafından sabitlenen kısayolları taşır.
- Dashboard: yalnızca seçilen widget'lar ve günlük özet; launcher kurulu görünür modüller; View all ve arama ile diğerlerine erişim. Yeni modüller kendiliğinden tüm yüzeylere eklenmez.
- Modül ekranı: yalnızca bağlama uygun araçlar, birincil aksiyon öncelikli; ikincil işlemler menü veya detay ekranında. Gereksiz tekrar eden butonlar yok.
- Settings: ortak yönetim, Module Manager, Model Manager, entegrasyonlar; Advanced altında gelişmiş seçenekler. Developer Studio ve Inspector geliştirici modunda veya açık istekle erişilir. Teknik servislerin ayrı ayrı ana ekran ikonu olması gerekmez.
- Qne Design System: shadcn/ui üstünde ortak semantic token, tipografi, Lucide ikon, spacing, radius, animasyon, form, kart, dialog, toast, tooltip, skeleton, empty/error/offline state, erişilebilir odak ve klavye davranışı. SDK ve örnekler aynı bileşenleri kullanır; tema ve i18n host üzerinden sağlanır. Modül özel accent kontrollü; global stil sızıntısı yok. Görsel tutarlılık ve erişilebilirlik incelemesi yayın sürecine eklenir.

Önerilen Personal başlangıç kapsamı: Notes, Journal, Habits, Tasks/Planner, Vision Board/Goals; Fitness ve Finance öncelikli genişleme adaylarıdır. Kesin v1 kapsamı WP planında seçilir; mevcut WP-07/08 sıralaması otomatik değiştirilmez. Ortak editör, aktivite, bildirim, storage ve Qore altyapısı yeniden kullanılır. Örnek entegrasyon: tamamlanan antrenman ilgili habit ve goal ilerlemesini idempotent günceller; aynı veri tekrar girilmez. Bağımlı modül yoksa ana işlev çalışmaya devam eder.

## 53. Custom Marketplace Sources ve Module Inspector

Sonraki aşama: resmi registry varsayılan tek etkin kaynak; kullanıcı açıkça GitHub veya yerel katalog ekleyebilir. Kaynak başına kimlik, güven anahtarı, URL, cache, etkinlik ve izin politikası; namespace çakışması ve resmi modül taklidi engellenir. Harici kaynak resmi güven statüsünü miras almaz; doğrulama ve izolasyon zorunludur. Sürüm çözümleme kaynaklar arasında sessizce geçiş yapmaz. Company özel mağazaları geleceğe ayrılır. İlk sürüm için yeni backend veya repository gerekmez.

Developer-only Module Inspector: kayıtlı/aktif modüller, activation nedeni, route/action/widget sayıları, hata ve zamanlama, iş kuyruğu, izinler, SDK uyumluluğu, Qore bağlantısı ve mümkünse kaynak ölçümleri. Ölçülemeyen değerler unavailable olarak gösterilir; ortak process RAM'i modüle kesin olarak atfedilmez. Loglarda kişisel veri ve sırlar maskelenir.

## 54. Incremental CI, kapsam kontrolü ve kabul kriterleri

CI yalnızca değişen modülleri ve etkilenen bağımlılıkları doğrular/derler; ortak SDK, schema, toolchain veya güvenlik politikası değiştiğinde gerekli geniş doğrulama çalışır. Güvenilmeyen PR cache ve artifact'leri ayrı tutulur; lockfile, provenance, SBOM, immutable artifact, imza ve revocation kuralları bölüm 46 ile korunur. GitHub CI, depolama ve dağıtım limitleri ölçülür; sınırsız kapasite varsayılmaz.

WP-00/03: lazy activation, isolation, lifecycle, güvenli contribution prototipi; WP-04: Qore inactive discovery ve izinli aktivasyon; WP-05: progressive disclosure, merkezi design system, launcher/dock/settings, Store; WP-07/08: Personal entegrasyonları; WP-09: performans, erişilebilirlik, güvenlik ve hata kurtarma. Inspector orta öncelik; custom sources sonraki aşama. Üç aktif repository korunur.

Kabul testleri: çok sayıda kurulu modülde yalnız ihtiyaç duyulan runtime başlar; disabled modül aksiyonu çalışmaz; modül hatası host'u çökertmez veya güvenli kurtarma sağlanır; yeni kurulum global arayüzü otomatik kalabalıklaştırmaz; tema/dil değişimi uyumlu modüllere yansır; klavye ile temel görevler tamamlanır; offline kişisel modüller çalışır; değişmeyen modüller gereksiz derlenmez; ortak bağımlılık değişimi etkilenenleri doğrular. RAM, başlangıç süresi ve arayüz performansı ölçülmeden başarı iddia edilmez.

v0.7 karar kaydı: Personal-first sade UX, progressive disclosure, merkezi tasarım ve contribution points, lazy activation, lifecycle/hata izolasyonu, incremental CI; geliştiriciye özel Inspector ve sonraki aşamada custom marketplace. Teknik örnekler ve kapsam sıralaması öneridir, uygulama henüz yoktur. v0.6 korunmuştur.


## 55. Architecture Closure Review — kapsam ve karar önceliği

v0.8, v0.7 kapsamını korur. Yeni ürün özellikleri eklenmez. Bu bölüm ve 56–60, çelişen eski teknik önerilerin üzerinde geçerli kapanış önerileridir; deney sonucu değildir. Personal Windows-first, üç repository, source-first CI, sade UI ve dinamik modüller korunur. İlk dikey dilim Notes + Tasks/Habits örneği; Vision/Goals, Journal, Fitness ve Finance sonraki Personal dilimleri. WP-08 tamamının v1 için zorunlu olmadığı korunur. Mobil, Company, genel AI ve custom marketplace ertelenir. Marka ve lisans uygunluğu yayın öncesi kapıdır.

## 56. Güven sınırları ve dağıtım

- Resmi imzalı modüller trusted React runtime; üçüncü taraf aynı JS context içinde çalıştırılmaz. Declarative UI ve izole WebView adayları; WASM hesaplama izolasyonu UI izolasyonunun yerine geçmez. Host kaynak kimliğini kendisi belirler, manifestteki kimlik beyanına güvenmez. IPC default deny, profil/modül/aksiyon kapsamı, ağ ve dosya erişimi deny-by-default; native DLL yok. Developer Mode sınırları kaldırmaz. Community yayın kapısı negatif erişim, XSS, network exfiltration, crash ve resource exhaustion testleri geçene kadar kapalı.
- Dinamik activation/unload spike: iki gerçek modül, sürüm geçişi, route/action iptali, listener/timer temizliği, restart fallback. JS cache temizlenmiş varsayılmaz. UI hata sınırı güvenlik sandbox değildir.
- Source-first PR CI read-only, secrets yok, güvenilmeyen kod self-hosted runner üzerinde yok. pull_request_target ile untrusted checkout/build yok. Review sonrası build de secrets olmadan; imzalama ayrı korumalı job, doğrulanmış digest/provenance; workflow ve action commit pinleri, lockfile, SBOM, dependency/license audit. Incremental affected graph, ortak SDK değişiminde geniş test. PR cache/artifact güven sınırı ayrıdır.
- TUF uyumlu istemci değerlendirilir: root trust, key rotation, metadata expiry, monoton sürüm, revocation, immutable artifact, hash/signature. Offline kurulu modül çalışabilir; eski/expired katalogdan yeni kurulum default deny. Kontrollü rollback yalnız güvenli ve veri şeması uyumlu sürüme. ZIP traversal, symlink, decompression bomb, disk full, power loss testleri. Staging + durable journal + recovery; filesystem ve DB tek atomik transaction varsayılmaz.

## 57. Veri, işler ve entegrasyon güvenilirliği

Rusqlite + bounded dedicated DB worker başlangıç adayı; SQLx ile ölçüm gerekirse karşılaştır. SQLCipher bundled Windows build, WAL/FTS5, migration, backup ve restore testleri. Profil başına ayrı DB/anahtar; modül scoped API, arbitrary SQL yok. DB şifreleme ile UI lock ayrı. OS credential store, AEAD medya/yedek, Argon2id ve kurtarma politikası; anahtar kaybı senaryosu test edilir. Yedek snapshot DB ve asset referansları tutarlı, restore önce staging, doğrulama ve explicit switch. Finance sabit hassasiyet/minor units, currency; recurrence IANA timezone, DST ve yerel takvim testleri.

Transactional outbox, versioned event envelope, unique event ID, idempotent consumer, retry/dead letter. Job queue lease/heartbeat, bounded concurrency, cancellation, checkpoint, restart recovery; external side effect için idempotency mümkün değilse reconciliation ve kullanıcı onayı. Test: workout tamamlanınca habit/goal/timeline bir kez güncellenir, crash sonrası eksik işler tamamlanır. Modüller birbirinin tablolarına yazmaz. OAuth system browser PKCE, minimum scope, token revoke/refresh; Google policy ve dağıtım doğrulaması ilgili WP öncesi. Drive upload verify before cleanup korunur.

## 58. Performans ve model doğrulaması

WebView2 Evergreen, gereksiz instance yok, güven sınırları uğruna izolasyon maliyeti kabul edilir; suspend/reuse yalnız güvenli ve desteklenen durumda. IPC batch, lazy route, virtualization, selective state, thumbnail/cache quota, bounded Rust workers, on-demand STT/OCR/embedding. Ölçüm tüm process tree, private working set ve commit ayrı, CPU örnekleme aralığı ve donanım kaydı; cold/warm p50/p95, first meaningful content, 8h soak, 100 inactive module, 100+ route transitions, 4/8/16GB RAM. Hedefler: background 100MB, normal 200MB, heavy 350MB, normal+STT 500MB (yeni öneri), idle CPU avg <1%, cold <2s, warm <1s, route <100ms, 60FPS, search <100ms. Hedefler ölçülmedi; güvenlik veya veri bütünlüğü performans için düşürülmez. Baseline sonrası ADR ile revize edilir.

Qore exact/grammar/fuzzy/embedding kademeli; exact <5ms, embedding toplam <150ms hedef. Negation ve typed slots deterministik kontrol, ambiguity clarification, permission recheck execution. Önerilen corpus 1000 TR, 500 EN, 300 ambiguous/negative, 200 denied/risky; 10k targets; exact ve yetkisiz işlem engelleme testlerinde %100. Semantic doğruluk ve p95 raporlanır, eşikler corpus baseline sonrası belirlenir.

STT: Seda Tiny 4.5M, Seda v0.2 66M, oayk Turkish Zipformer ~20M, Duyu Small ve gelecekte Kaiwen Speech. Sherpa-ONNX Rust + CPAL aday. Ortak corpus WER/CER, hızlı konuşma, hotwords, punctuation/ITN, first partial/final p95, RTF, RAM/CPU, Windows packaging, model license/data provenance. Model seçimi ölçüm sonrası. OCR Tesseract5 vs Windows OCR; capture xcap vs Windows Graphics Capture; global dictation, shortcut, Snap/DPI, accessibility ve ElevenLabs UI ilgili spike ile doğrulanır. CLI kota API ve Colab status varsayılmaz.

## 59. Açık karar kayıtları ve WP-00 kapıları

| ID | İş | Çıkış kanıtı | WP |
|---|---|---|---|
| G01 | Runtime ve izolasyon | iki modül, negatif erişim, crash, hot reload/restart | 00/03 |
| G02 | Storage/crypto | Windows build, encrypted DB, key recovery, backup/restore | 00/02 |
| G03 | Update trust | imza, expiry, rollback/revocation, crash injection | 00/03 |
| G04 | CI trust | untrusted PR no secrets, build/sign separation, provenance | 00/01/03 |
| G05 | SDK/contracts | versioned schema, producer/consumer tests, ownership | 00/01/04 |
| G06 | Job/event recovery | durable queue, idempotency, crash/restart | 00/02 |
| G07 | Performance | reproducible baseline, process tree, soak and scale | 00/05/09 |
| G08 | Qore | TR/EN corpus, denial, ambiguity, latency | 00/04 |
| G09 | Speech/OCR/OS | benchmark, licenses, Windows packaging and privacy | 06/08 |
| G10 | UX | progressive disclosure, contribution points, keyboard, theme | 05/07 |
| G11 | Distribution | GitHub quotas, installer signing, brand/license, SBOM | 01/09 |
| G12 | Integration | OAuth scopes, Drive recovery, API limits, no assumed quotas | 08 |
| G13 | Portable data | schema version, asset integrity, migration/restore | 02/09 |
| G14 | Mobile/Company | deferred, sync conflict policy and server threat model | future |

Her gate için owner, baseline commit, test command, raw evidence, ADR, pass/fail ve rollback yazılır. WP-00 kritik prototipler geçmeden ilgili üretim mimarisi kilitlenmez. G09–14 tümü WP-00 blocker değildir; ilgili özellik/yayın öncesi kapıdır. Community güvenlik kapısı geçmezse official-only Personal geliştirmesi devam eder. İlk sürüm kesin modül kapsamı ve marka/lisans kullanıcı/maintainer onayı bekler.

## 60. Araştırma kaynakları ve kapanış durumu

Bu tur incelenen kaynaklar:
- https://v2.tauri.app/security/ ve https://v2.tauri.app/security/capabilities/ — IPC trust boundary.
- https://docs.github.com/en/actions/reference/security/securely-using-pull_request_target — PR güvenliği.
- https://theupdateframework.io/docs/security/ — update trust ve rollback/freeze.
- https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/performance — WebView performansı.
- https://github.com/rusqlite/rusqlite — SQLCipher build features.
- https://docs.rs/sherpa-onnx/latest/sherpa_onnx/ — Rust inference API.
- https://huggingface.co/atasoglu/seda-v0.2-tiny ve https://huggingface.co/oayk/zipformer-asr-turkish-v1 — model adayları.

Bu kaynaklar uygulanabilirlik yönü gösterir, Qne üzerinde test kanıtı değildir. Marka taraması, GitHub kota ayrıntıları, Google OAuth, OCR, Windows native API, TUF Rust istemci seçimi, lisans incelemesi ve benchmark henüz tamamlanmadı. Ürün gereksinimi toplama kapanabilir; teknik tasarım doğrulaması WP-00 ile başlar. v0.8 planlama kapanış adayıdır, uygulama veya release onayı değildir. v0.7 korunmuştur.


## 61. v1.0 — Ürün planlama kapanışı ve karar otoritesi

24 Aralık 2026: ürün sahibi planlama aşamasını kapatmıştır. Bu belge geliştirme baseline'ıdır; yazılımın v1.0 release'i değildir. Bölüm 61–65, çelişen önceki önerilerin üzerinde geçerlidir; eski bölümler tarihsel bağlam olarak korunur. Yeni özellikler backlog'a yazılır, kapsam değişimi kullanıcı onayı ve ADR gerektirir. Windows-first Personal, sade UX, local-first, üç aktif repo, bağımsız Qore, source-first yayınlama ve güvenli modül sınırları bağlayıcıdır. İlk dikey dilim Notes + Tasks/Habits; ardından Vision/Goals, Journal, Fitness, Finance. Bunlar ilk Personal hedefleridir; diğer WP-08 özellikleri ayrı dilimlere ayrılır. Company, mobil, genel AI, özel mağazalar sonraki aşamadır. Teknik adaylar ölçümle seçilir; açık gate'ler kapatılmış sayılmaz. Güvenlik veya veri bütünlüğü hedefleri performans uğruna gevşetilmez.

## 62. Repository bootstrap ve sahiplik

Önerilen sahip Kaiwen Technologies organizasyonu (`kaiwen-technologies`); kişisel hesap maintainer olarak çalışır. Kullanıcı üç boş repository oluşturur; mevcut isim çakışması ve marka uygunluğu doğrulanmamıştır. Başlangıçta private önerilir; public açılış lisans, secret taraması ve güvenlik incelemesi sonrası kullanıcı onayıyla. Registry public katkı kabul edeceği zaman public yapılır. GitHub planına bağlı branch protection özellikleri doğrulanır; mümkün değilse eşdeğer manuel merge kontrolü uygulanır.

| Repo | Description | Topics |
|---|---|---|
| qne | A local-first, modular personal workspace for Windows, powered by Rust and Tauri. | tauri, rust, local-first, productivity |
| qore | A lightweight, framework-agnostic semantic UI engine for intent resolution and typed actions. | rust, semantic-ui, intent-resolution, voice-interface |
| qne-registry | The module registry and automated source-first publishing pipeline for Qne. | module-registry, plugins, github-actions, developer-tools |

GitHub'da README, .gitignore ve license otomatik eklenmeden boş repo oluşturulması önerilir. Lisans kararı açık; public görünürlük açık kaynak lisansı yerine geçmez. Qore/SDK için MIT/Apache-2.0 adayları; kullanıcı onayı olmadan lisans seçilmez. Gelecekteki qne-server, qne-enterprise, qne-license-tools şimdi oluşturulmaz. Yerel parent C:/dev/active/qne-platform git repo değildir. Altında qne, qore, qne-registry ve gerektiğinde worktrees. Remote URL ve erişim kontrolü gerçek repo oluşturulduktan sonra doğrulanır. Master belge qne/docs/specifications/MASTER_SPECIFICATION.md altında tek otorite; diğer repo belgeleri sürüm/commit referansı verir.

## 63. Claude Code — kontrollü mühendislik yürütme sözleşmesi

Ana ajan önce bu belgenin tamamını okur, mevcut dosyaları ve git durumunu inceler, araç sürümlerini ve erişimi doğrular. Her repo için AGENTS.md, CLAUDE.md, README, ROADMAP, ARCHITECTURE ve ilgili ADR/work-package belgelerini kapsamla uyumlu oluşturur; CLAUDE.md AGENTS.md'ye referans verir, ajan keşfi doğrulanır. Mevcut kullanıcı değişiklikleri korunur. WP-00 ile başlanır; minimal spike'lar üretim mimarisi yerine geçmez. WP-01 temel mühendislik altyapısı, WP-02 core, WP-03 modül, WP-04 Qore, WP-05 UX, WP-06 speech altyapısı, WP-07 Personal, WP-08 kontrollü genişleme, WP-09 release hardening. Bağımlılık grafiği esas alınır; bağımsız işler paralel olabilir. Her WP için baseline, scope/out-of-scope, acceptance, risk, test, benchmark, rollback, ADR ve sonuç kanıtı tutulur. Alt ajan sayısını ana ajan belirler; ayrı worktree/branch, çakışmayan dosya sahipliği, ortak sözleşmeler önce. Ana ajan entegrasyon ve bağımsız review sorumluluğunu taşır. PR'lar repo bazlı, çapraz repo pin ve merge sırası belgeli. Kullanıcı onayı olmadan public release, visibility değişikliği, lisans seçimi, secret paylaşımı, destructive git, merge veya dış sistemde ücretli işlem yok. Başarısız gate'de ilgili bağımlı işi durdur; bağımsız güvenli işleri sürdür. Testleri uydurma, atlanan testleri açıkça raporla. Bütün projeyi tek PR'da yazma; her WP sonunda doğrulanabilir durum raporu ve sonraki adım üret. Kullanıcıya yalnız gerçek karar/engel gerektiğinde sor; geri alınabilir teknik kararları ADR ile kaydet.

## 64. Model indirme yasağı ve modelden bağımsız altyapı

Başlangıçta hiçbir model ağırlığı, tokenizer/model bundle, OCR language model, eğitim veri seti veya büyük inference artifact indirilmez; otomatik download, onboarding download, CI download, model hub fetch ve Ollama pull kapalıdır. Normal build/test için gerekli kaynak bağımlılıkları ayrı kategoridir; kilitli sürümler ve lisans denetimiyle minimum gerekli olanlar kullanılabilir. Mevcut yerel modeller otomatik çalıştırılmaz; kullanıcı izniyle ileride kullanılabilir. SpeechProvider, EmbeddingProvider, OCRProvider ve AIProvider arayüzleri; Model Manager metadata, durum, doğrulama, progress/cancel ve izin akışı modelden bağımsız hazırlanır. Mock/fake provider ve küçük sentetik fixture ile test yapılır; fake çıktılar gerçek doğruluk kanıtı değildir. Qore exact/grammar/fuzzy yolunda model gerekmez. WP-06 ve model gerektiren G08/G09 testleri altyapı tamamlandıktan sonra kullanıcı açıkça model indirmeye izin verene kadar pending/blocked olarak kalır. Bu engel diğer bağımsız Personal işlerini durdurmaz. İzin aşamasında aday, kaynak, lisans, boyut, disk/RAM ve benchmark planı sunulur. İlk kurulum model olmadan çalışır; model eksikliği uygulamayı kilitlemez.

## 65. Kapanış ve başlangıç teslimatı

Ürün planlaması CLOSED / feature freeze; engineering NOT STARTED. WP-00 açık, G01–G14 kanıtları bekliyor. Marka, lisans, Windows API, model seçimi, güvenli izolasyon ve gerçek performans doğrulaması açık. İlk teslimat: üç repo bootstrap, ortak sözleşme taslağı, WP-00 planı ve model gerektirmeyen minimal spike kanıtları; sonraki WP'ler kanıtla ilerler. Community store güvenlik kapısı geçmeden açılmaz. Doküman v1.0 kullanıcı tarafından geliştirme başlangıcı için kullanılabilir; önceki v0.8 korunur. Bu sürüm yeni araştırma veya benchmark sonucu iddia etmez.
