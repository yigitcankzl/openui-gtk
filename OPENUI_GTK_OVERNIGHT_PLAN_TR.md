# OpenUI GTK — Overnight Autonomous Build Plan (Türkçe)

**Proje:** `openui-gtk` · **Kategori:** Renderer, Burn The Chat · **Lisans:** MIT (proje kodu; tüm upstream lisans bildirimleri korunacak)

**Proje sloganı:** Stream AI-generated interfaces directly into native GTK4 applications. No browser, no WebView, just GTK.

## 0. Amaç ve temel kurallar

Amaç bir chatbot uygulaması değil, yeniden kullanılabilir native GTK4 renderer SDK'sı geliştirmektir. Host uygulama bir `LibrarySpec`, OpenUI Lang stream'i ve izin verilen tool callback'lerini sağlar. SDK bunları aşamalı olarak etkileşimli native GTK widget'larına dönüştürür. Tam ve doğru davranış, tekrarlanabilir performans ölçümleri ve gerçek kullanım örnekleri gösterilecektir.

Godot bağımsız bir submission olarak kalmalıdır. Godot projesinin demo veya teslim materyallerini tekrar kullanma; GTK projesini Godot portunun yeniden adlandırılmış sürümü olarak sunma. Upstream bağımlılıkları uygun atıf ve lisanslarla kullan. Bu repository'de Application veya Wildcard kategorilerine yönelik çalışma başlatma.

Öncelik sırası: dil ve runtime doğruluğu → native rendering ve etkileşim → streaming sırasında widget kimliğinin korunması → tekrarlanabilir teknik kanıtlar → görsel ve ürün kalitesi. Yüzeysel coverage rakamları yerine gerçek implementasyonu tercih et. Desteklenmeyen özellikleri sessizce basitleştirme. Çalıştırmadığın testleri başarılı olarak gösterme. Secret, yerel cache veya büyük binary dosyalarını commit etme.

WebKit, HTML renderer, Electron, uzak sunucuda oluşturulmuş UI ekran görüntüleri ve modelin ürettiği Rust/CSS/shell kodunun çalıştırılması yasaktır. Cairo, Pango ve librsvg native rendering yardımcıları olarak kullanılabilir. Testler ve offline demo bir LLM bağlantısına bağımlı olmamalı. Önce Linux; diğer platformlar ancak doğrulanırsa desteklenecek.

### Dil kuralı (zorunlu)

Bu plan ve geliştiriciyle yürütülen çalışma açıklamaları Türkçe olabilir. Ancak **repository'nin bütün ürün ve geliştirme çıktıları İngilizce olacaktır**:

- Kaynak kodu, identifier'lar, değişken, fonksiyon, struct, trait, module ve API isimleri.
- Dosya ve klasör adları, kod yorumları, rustdoc, commit mesajları, issue/PR başlıkları ve açıklamaları.
- README, API dokümantasyonu, STATUS.md, hata mesajları, log'lar, test isimleri, fixture açıklamaları ve benchmark raporları.
- UI metinleri, demo prompt'ları, örnek veriler, video altyazıları, sosyal medya paylaşımı ve yarışma submission metni.

Kullanıcının kendi uygulamasında farklı dillerde içerik oluşturabilmesi engellenmemelidir. İngilizce kuralı proje tarafından yazılan varsayılan içerik ve geliştirme çıktıları içindir; renderer Unicode ve çok dilli model çıktısını desteklemelidir. Kod örneklerini ve upstream API isimlerini Türkçeleştirme.

### Yerel repository kaydetme kuralı (zorunlu)

- Çalışmayı kullanıcının açtığı **mevcut yerel Git repository'sinde** yürüt. Başlangıçta `pwd` ve `git rev-parse --show-toplevel` komutlarıyla gerçek repository kökünü doğrula; başka bir klasördeysen doğru yerel repository köküne geç. Repository bulunamazsa yeni bir proje/repository uydurma; kullanıcıdan doğru klasörü açmasını iste.
- Bu plan dosyasını repository kökünde tam olarak `OPENUI_GTK_OVERNIGHT_PLAN_TR.md` adıyla sakla. Kullanıcı dosyayı henüz köke koymadıysa mevcut plan içeriğini bu dosyaya oluştur; içeriği kısaltma veya üzerine yazma.
- Kaynak kodu, testler, dokümantasyon, `STATUS.md`, `TASKS.md`, benchmark sonuçları, screenshot'lar, demo kayıtları, release paketleri ve diğer bütün nihai çıktıları bu yerel repository altında tut. Önerilen `artifacts/`, `docs/`, `scripts/`, `examples/` ve `dist/` dizinlerini repository içinde kullan.
- `/tmp`, sistem geçici dizinleri veya home dizini yalnızca geçici build/cache/intermediate dosyalar için kullanılabilir. Kullanıcının sabah incelemesi gereken hiçbir nihai dosya yalnızca geçici dizinde kalmamalı; oturum bitmeden repository içine kopyalanmalı.
- GitHub'a yeni repository oluşturma, remote ekleme/değiştirme, `git push`, deploy, publish veya yarışma submission işlemi yapma. Yerel dosya değişikliklerini kaydet; commit oluşturma yalnızca kullanıcı açıkça izin verdiyse. Mevcut kullanıcı değişikliklerini asla silme veya ezme.
- Her ana aşama sonunda `git status --short` ve değişen dosyaları kontrol et. Son raporda repository'nin tam yerel yolunu, planın kaydedildiği yolu, oluşturulan önemli dosyaları ve commit/push yapılmadığını açıkça belirt.

## 1. Phase 0 — fizibilite prototipi ve kapsamın sabitlenmesi

- Güncel yarışma kurallarını ve integration listesini kontrol et; mevcut GTK renderer projelerini araştır. Sonuçları ve kontrol tarihini `docs/DECISIONS.md` dosyasına kaydet. Önceden var olan bağımlılıkların kullanımıyla ilgili kuralları ve lisanslarını kontrol et. Resmî son teslim tarihini doğrula; resmî tarihi yalnızca teslim hazırlığı için kaydet; bütün yerel çıktıları bu oturumda üret.
- Upstream `thesysdev/openui` spec ve fixture commit'ini, Intelligent UI `LibrarySpec` sürümünü ve referans renderer sürümünü kesin olarak sabitle. Hash, lisans ve tarihi `UPSTREAM.md` dosyasında tut. `coverage.json` dosyasını doğrudan sabitlenen spec'ten üret. 50 component ve 59 function önceki Godot kapsamına dayanan geçici hedeflerdir; yeni checkout için kesin sayılar değildir. Testleri geçirmek amacıyla upstream expected fixture'larını değiştirme.
- `openui-lang` 0.1.1 (https://docs.rs/openui-lang/0.1.1/openui_lang/) kütüphanesini değerlendir. Bu, wenod tarafından geliştirilen **resmî olmayan** Rust portudur. Gerekirse alternatif `openui` crate'ini incele. Lisansı, dependency tree'yi, state ve effect semantiğini, runtime tree identity/provenance desteğini, `Stream`, `Runtime`, `merge`, `deliver`, `Effect` ve builtin desteğini doğrula. Dokümantasyonu 1.0 fixture'larında 59 program ve 12 interaction testinin başarılı olduğunu ve Lang 1.1 desteğini belirtiyor; prompt generation, dataSources ve provenance desteğini ise kapsam dışı bırakıyor. Bağımlılığın testlerini GTK testleri olarak gösterme. Güncel sabitlenmiş upstream fixture'larıyla karşılaştır; eksik conformance case'lerini ekle. Dependency sürümünü ve lockfile'ı sabitle. Gerekirse minimum değişiklikle vendor/fork yap; atıf ve upstream patch notlarını koru. Belgelenmiş bir engel yeniden kullanımı imkânsız kılmadıkça parser'ı yeniden yazma.
- Küçük bir prototip oluştur: Card içinde Text, Input ve Button stream et; gerçek GTK input'u bound state'i değiştirsin; bir host Query ve Mutation çalışsın; sonraki chunk kardeş bir widget eklerken metin ve focus korunsun. X11/Wayland veya Xvfb altında gerçek GTK penceresi çalıştır. `pkg-config` ile GTK ve libadwaita sürümlerini doğrula. Yerel dağıtımla uyumlu en düşük desteklenen sürümleri seç (Ubuntu 24.04/GTK 4.14 adaydır, kesin gereksinim değildir). SDK'da `adwaita` feature'ı optional, showcase'te zorunlu olsun. MSRV, minimum GTK sürümü ve dağıtım kurulumunu belgele.
- **GO gate:** Derleme, native pencere, streaming, state, callback ve widget identity smoke testleri geçmeli. Upstream identity eksikse widget kapsamını genişletmeden adapter içinde stable key mapping oluştur. Core entegrasyon başarısızsa birkaç odaklı teşhis/çözüm döngüsü uygula; aynı başarısız yaklaşımı tekrar etme; düzelt, minimal fork yap veya ilan edilen kapsamı azalt. Sonu belirsiz bir parser rewrite başlatma.

## 2. Repository ve mimari

```text
openui-gtk/
  Cargo.toml / Cargo.lock / rust-toolchain.toml
  crates/openui-gtk/src/
    lib.rs                 # public SDK exports
    view.rs                # GTK container + lifecycle
    session.rs             # per-view runtime, stream, generation
    runtime_adapter.rs     # pinned upstream bridge; no GTK types
    reconcile.rs           # keyed tree diff/patch
    registry.rs            # native widget factory/update contracts
    effects.rs             # host tool/action dispatcher
    bindings.rs            # two-way state, signals, validation
    resources.rs           # images/icons/cache/limits
    theme.rs               # semantic style tokens
    diagnostics.rs         # parse/render/effect problems
    widgets/               # layout, text, forms, data, svg, media
  crates/openui-gtk-demo/   # libadwaita showcase launcher
  crates/openui-gtk-tests/  # fixture runner and GTK integration
  specs/                   # pinned LibrarySpec, notices
  tests/fixtures/          # upstream + separate local regressions
  examples/hello/          # minimum dependency usage
  examples/inventory/      # real local DB interactions
  examples/system/         # read-only system inspector
  recordings/              # real, labelled offline streams
  benches/                 # parser, reconcile, frame measurements
  docs/                    # architecture, API, coverage, evidence
  .github/workflows/       # CI, release
  packaging/               # Flatpak manifest if ready
  README.md / LICENSE / THIRD_PARTY_NOTICES / UPSTREAM.md
```

İşlem hattı: transport (optional) → UTF-8/SSE decoder → Stream → Runtime → normalized render tree + effects → keyed reconciler → native GtkWidget tree. Kullanıcı etkileşimleri binding ve Runtime üzerinden geri iletilir; effects kayıtlı host handler'larına yönlendirilir.

Transport, runtime adapter, renderer ve demo birbirinden ayrılmalı. SDK belirli bir model sağlayıcısına bağlı olmamalı. Her view kendi state'ini ve request generation bilgisini tutmalı; view'lar arasında global state olmamalı. Bütün GTK işlemleri GLib main context üzerinde gerçekleştirilmeli. Network ve decoding işlemleri UI thread dışında, bounded channel ve cancellation ile yürütülmeli. Thread'ler arasında yalnızca immutable/owned data aktar; GTK nesnelerini thread'ler arasında gönderme. Mutable borrow sürelerini kısa tut ve senkron signal reentrancy sorunlarından kaçın.

### Önerilen SDK arayüzü (tasarım taslağı, mevcut API değil)

`OpenUiView::new(library, options)`, `.widget()`, `.push(chunk)`, `.finish()`, `.set_program(source)`, `.apply_patch(source)`, `.reset()`, `.cancel()`, `.state_snapshot()`, `.diagnostics()`, `.register_tool(name, handler)`, `.register_component(name, factory)`, `.on_event(callback)`, `.set_theme(theme)`.

Structured error döndür. Replay transport, metrics ve diagnostic hook'larını sun; alttaki runtime API'sinin tamamını SDK'nın public contract'ı olarak dışarı açma. Factory'leri create/update/mount/unmount operasyonlarıyla tasarla. Hangi prop değişikliklerinin widget replacement gerektirdiğini belirt. İlk günden minimum örnek ve İngilizce rustdoc ekle.

## 3. Phase 1 — renderer temeli

- Node'ları normalize et: component type, stable identity, typed props, slots/children, bindings ve action plans. Varsa source statement ID'yi koru. Tekrarlanan component kullanımını yalnızca type veya text ile değil, stable item key/occurrence path ile ayır. Kimliği belirsiz anonymous child'larda positional fallback davranışını belgele. Aynı reference'ın birden fazla kullanımını tek node olarak değerlendirme. Farklı component library ve spec signature'ları için host registry kullan; bilinmeyen component'ler görünür fallback ve diagnostic üretmeli.
- Temel layout'lar: Col/Row/Box → GtkBox veya custom layout manager; Grid → GtkGrid veya custom responsive layout; Card → GtkFrame/Box + CSS; Spacer, Divider, List, ListItem, Popover ve Carousel. Sadece görsel benzerlik değil; gap, padding, wrap, justify, align, size ve overflow davranışlarını da uygula. Güvenli olmayan genel reparenting yerine container'a özgü child reconciliation API'lerini kullan.
- Text, Title, Label, Caption, Badge, Link, Quote ve Code için native GTK label, text view ve button kullan. Modelden gelen metin/markup'ı escape et. Scoped semantic CSS class, icon name veya lisanslı SVG kullan. Light/dark/high contrast ve font scaling destekle. Modelin keyfî stylesheet enjekte etmesine izin verme.
- Sabitlenmiş coverage matrix'ten yaklaşık 50 component'lik gallery üret. Her desteklenen component için gerçekçi fixture, screenshot ve prop/behavior testleri bulunmalı; missing/partial durumlar açıkça raporlanmalı.
- **Gate:** Nested layout ve responsive resize fixture'ları geçmeli. Unknown/malformed component'ler crash oluşturmamalı. Stable text güncellemeleri tam widget ağacının yeniden kurulmasını gerektirmemeli.

## 4. Phase 2 — formlar, runtime ve etkileşimler

- Button, IconButton, Pressable, Input, TextArea, Select, SegmentedControl, Slider, Checkbox, RadioGroup, DatePicker, Timer, Form. GTK native widget'ları (Entry, TextView, DropDown, Scale, CheckButton, Calendar vb.) kullan. Default, disabled, required, keyboard, value binding, min/max/step ve error state'lerini sabitlenen schema ile tam eşleştir.
- Two-way binding ve signal guard: Model güncellemeleri duplicate user event üretmemeli; kullanıcı değişiklikleri runtime'ı hemen güncellemeli. İlgisiz değişikliklerde selection/caret, focus ve scroll korunmalı. Açık state değişikliğinde ilgili control bilinçli olarak güncellenmeli. Formlarda validation error, accessible label, keyboard submission ve doğru payload semantiği uygulanmalı. Mümkünse upstream action plan semantiğini kullan; yaklaşık davranışları yeniden icat etme.
- Query ve Mutation işlemlerini allowlist'teki host handler'larına yönlendir; Fetch, Wake, Event ve redraw için runtime effect API'sini kullan. Async request ID, stale reply rejection, timeout, cancellation, error state ve duplicate action handling ekle. Partial stream üzerinden spekülatif mutation başlatma. Streaming query davranışını sabitlenen spec'e göre doğrula. User action'lar runtime ve host policy tarafından kontrol edilmeli. Modelin keyfî komut çalıştırmasına asla izin verme.
- Upstream program testlerini ve **gerçek widget üzerinden çalışan interaction fixture'larını** çalıştır: GtkEntry'ye yaz, GtkButton'a bas, seçenek seç, effect log'larını, final state'i ve validation'ı kontrol et. Duplicate effect ve stale response testleri ekle. Runtime-only sonuçları native L2 integration sonuçlarından ayrı tut.
- **Gate:** Sabitlenen L1 ve uygulanabilir native L2 interaction case'lerinin tamamı geçmeli; duplicate mutation ve kayıtlı olmayan tool execution olmamalı.

## 5. Phase 3 — gelişmiş widget'lar ve tam coverage

| Bileşen ailesi | Implementasyon notları |
|---|---|
| Table | GtkColumnView + list model/factory; sortable column, numeric alignment ve gerçek interactive component cell. Recycling sırasında signal ve binding'leri sıfırla. Küçük tablo fallback'i ancak belgelenmişse kullanılabilir. |
| Chart | Cairo/GTK DrawingArea; bar, line, area, pie/donut, scatter, stacked; scale, label, legend, hover ve empty data durumları; erişilebilir metin/tablo alternatifi. |
| SVG | Doğrulanmış SVG primitive'lerini native Cairo veya librsvg ile render et: G, Rect, Circle, Ellipse, Line, Path, Polygon, Polyline, SvgText. Gerektiği şekilde viewBox, nested transform, clipping, arc, compound hole ve fill rule desteği. Keyfî external reference/script kabul etme. |
| Image | GtkPicture, fit/aspect, explicit resolver üzerinden yerel asset; sınırlı HTTP(S) fetch yalnızca host izin verirse; placeholder ve alt text. |
| Markdown | CommonMark parser (ör. pulldown-cmark) + GTK text tag/child widget. Nested list, code, table, link; raw HTML çalıştırılmaz. |
| Math | Native Pango/Cairo math typesetting veya lisansı doğrulanmış izin verici layout library; önce yaygın TeX. Tam TeX mümkün değilse partial olarak raporla. Gizli web rendering yok. |
| Flashcard / Celebration | Native widget stack ve sınırlandırılmış animation; keyboard ve reduced-motion desteği. |
| Functions | Sabitlenen spec'teki her function'ı listele. Upstream runtime sonuçlarını referansla karşılaştır; date/time zone/Unicode ve nonfinite edge case'leri dahil et. Bir function adının bulunmasından tam destek sonucu çıkarma. |

`full`, `partial`, `missing` statüleriyle coverage raporu oluştur. Kesin prop/function limitlerini, fixture linklerini ve teknik kanıtları ekle. Dil uyumluluğu, widget davranışı ve visual parity ayrı değerlendirilmelidir. 1.1/1.2 eklemelerini yalnızca sabitlenen kapsamda varsa dahil et. Desteklenmeyen dataSources/provenance özelliklerini açıkça belirt veya gerekiyorsa implemente edip test et. Aynı `.oui` girdilerini resmî React renderer ile karşılaştır; farklı toolkit'ler arasında piksel piksel eşitlik iddia etme.

**Gate:** Öncelikli bütün component'ler kullanılabilir olmalı; spec'teki her entry raporda bulunmalı. Zaman kısıtlıysa sıra dışı Math edge case'lerinden önce Table/Chart/Form/SVG tamamlanmalı. Sahte %100 coverage yok.

## 6. Phase 4 — streaming ve performans

- Keyfî chunk sınırlarında, forward reference ve partial value durumlarında progressive rendering. Upstream destekliyorsa tamamlanan statement'lar tekrar parse edilmemeli; bunu varsaymak yerine ölç. Final response'u bekleme. Stable key + type eşleşiyorsa widget instance'ı korunmalı. Yalnızca değişen prop'ları güncelle; child insert/remove/move işlemlerini reconcile et, etkilenen binding'leri güncelle. Removal sırasında signal handler, timer ve resource'ları temizle. Destroy edilmiş widget'ı tekrar kullanma.
- Faydalı olduğunda GTK güncellemelerini frame cadence'e göre batch et (hedef 16 ms). Final state'i kaybetmeden ara redraw'ları birleştir. İlk faydalı widget bütün stream'i beklememeli. Bounded queue ile backpressure sağla; büyük girdileri iş yüküne göre parçalara böl. Profiling fayda gösteriyorsa ve thread safety izin veriyorsa parsing/evaluation işlemlerini main thread dışına al; aksi halde incremental iş yükünü frame bütçesine göre sınırla. Finish sırasında tam tree rebuild'den kaçın. Upstream final parse gerektiriyorsa onu ölç ve native reconciliation maliyetini ayrıca azalt.
- Metrikler: time to first chunk / first visible widget / final settle; parser/eval/diff/apply ayrı ayrı; widget create/update/destroy sayıları; p50/p95/p99/max update, kaçırılan frame'ler, RSS ve tekrarlanan session sonrası memory. 20/200/2000 statement, flat ve nested yapılar, chart/form içeren gerçek GTK penceresini compositor altında test et. Headless sonuçları ayrı etiketle. Aynı workload üzerinde naïve recreate-all baseline ile keyed reconciliation'ı karşılaştır. Fixed seed, makine bilgileri, exact commit, warmup ve tekrarlanan ölçümler; JSON/CSV ve reproduction command paylaş. Farklı donanımların ilgisiz sonuçlarını doğrudan karşılaştırma.
- Hedefler (henüz sonuç değil): tipik 200 statement UI için p95 apply <8 ms, frame bütçesi <16.67 ms, input/focus kaybı olmaması. Stress workload hedefi tutmasa dahi gerçek ölçümü raporla. Model/network latency ile renderer latency'yi ayır. Büyük finalize işlemleri >16.67 ms ise işaretle ve açıkla.
- Gerçek fixture corpus üzerinde deterministik seed ile en az 10.000 randomized stream fuzz testi çalıştır. Final state/tree'yi batch sonucu ile karşılaştır ve ara state geçerliliğini kontrol et. Karakter bazında bölme, network chunk'larında bölünen multibyte UTF-8, fence, comment, truncated input, duplicate ID, forward reference, unknown node, deep nesting, edit merge ve cancellation dahil edilmeli. Temsili stream'lerde gerçek GTK widget'larını test et; her parser fuzz çalışmasının GTK kullandığını iddia etme.
- **Gate:** Tanımlanan equivalence corpus'ta sıfır mismatch, integration testlerinde focus/caret/scroll/identity preservation, sıfır duplicate mutation ve gerçek çalıştırmalardan üretilmiş benchmark raporu.

## 7. Phase 5 — production kalitesi

- Yalnızca klavyeyle navigasyon, tab order, focus retention, accessible name/role, validation feedback, erişilebilir chart/table fallback ve focus çalmayan dynamic announcement. Orca ile gerçek desktop session'da doğrula; yalnızca headless accessibility assertion yeterli değildir. High contrast, dark/light, %100/%150/%200 scaling, reduced motion ve dar/geniş layout test et. Mümkünse X11 ve Wayland. GTK Inspector demosu native widget ağacını göstermeli.
- Güvenlik: sıkı host tool allowlist ve argument schema; destructive mutation için kullanıcı onayı. Host açıkça yetki vermedikçe shell/file-write/network işlemlerini varsayılan olarak engelle. Güvensiz URL scheme'lerini reddet. Image byte/dimension/time limitleri, local file path traversal engeli, SVG/markup/resource name sanitization. Program size/nesting/widget/evaluation step limitleri. View destroy sırasında timer ve request'leri iptal et; view'ları birbirinden izole et ve stale callback'leri reddet. API key yalnızca environment veya OS secret store'da tutulmalı; log/recording'lerde redaction yapılmalı. Offline default, live optional. Onaysız telemetry toplama.
- CI: `cargo fmt --check`, `clippy`, `cargo test --locked`, Xvfb altında pinned runtime/GTK fixture runner, deterministik fuzz (hızlı PR job, tam nightly veya release job), release build, clean install smoke ve `cargo doc`. CI için gereken bağımlılıkları kaydet. Bütün public example'ları boş host project içinde test et ve demo crate import edilmediğini doğrula. License check ve dependency audit ekle. Gerçek workflow'u çalıştır ve sonuçlarını linkle; testler geçmeden dekoratif success badge ekleme.

## 8. Phase 6 — demo uygulamaları

**Ana demo: Native GTK Live Workbench.** Sadece chat penceresi değil, ürün kalitesinde bir libadwaita uygulaması. Sol tarafta prompt/source ve streaming durumu, ortada native generated UI, açılıp kapanabilen sağ panelde canlı widget tree, state, diagnostics ve metrics. Native theme switch sistem veya kullanıcı tercihini takip etmeli. Açıkça etiketlenmiş offline replay, live mode ile aynı push pipeline'ını ve kaydedilmiş zamanlamayı kullanmalı. Live mode optional OpenAI-compatible SSE transport ve environment üzerinden seçilen provider kullanmalı. Demo çalıştırmak için API key zorunlu olmamalı. Kaynak kodu ve recording'leri paylaş; gizli scripted action'ları model üretimi gibi gösterme.

- Ana senaryo: SQLite destekli inventory/warehouse manager; gerçek read/write tool'ları. Prompt, filter/search, interactive cell içeren stock table, restock form ve chart üretir. Sonraki statement'lar gelirken input'a yaz; focus/caret korunsun. Yetkilendirilmiş mutation çalışsın ve Query refresh gerçek DB değişikliğini göstersin. State kaybetmeden tema değiştir ve pencereyi resize et. Açık bir demo reset button ile DB sıfırlanabilsin. Seed edilmiş sentetik veri kullan; kişisel dosya kullanma.
- İkinci örnek: system inspector; read-only sysinfo verisi (CPU/RAM/disk/process), dinamik chart ve filter. Destructive system operation yok. Hardcoded sonuçlara özel widget yerine farklı generated layout'ların çalıştığını göster.
- Minimum example: SDK kullanan 20–40 satırlık host kodu, demo import'u yok. Component gallery sabitlenen bütün entry'leri, accessibility ve stress sayfalarını kapsamalı. Demo'lar SDK'dan bağımsız olmalı. Gereksiz agent orchestration sistemi kurma.
- Live evaluation: bütçe elverirse 2–3 farklı modelde sabit, daha önce görülmemiş prompt'lar; başlangıçta toplam 20–30 call. Model/version, latency, usable vs strict clean, beklenen tool/component ve redacted raw output kaydedilmeli. Model hatalarını renderer kusurlarından ayır. Provider erişilemezse offline replay çalışmaya devam etmeli.

## 9. Phase 7 — paketleme, dokümantasyon ve teslim

- İngilizce `README.md`: tek cümlelik slogan, gerçek progressive native UI GIF'i, offline çalıştırmak için üç komut, minimum SDK örneği, mimari, live/offline ayrımı, kesin coverage ve limitler, benchmark kanıtı, CI, license ve credits. Linux paketleri ve kesin minimum GTK/libadwaita sürümlerini belgele. Test etmeden Windows/macOS desteği iddia etme. `docs/QUICKSTART.md`, `API.md`, `ARCHITECTURE.md`, `COVERAGE.md`, `BENCH.md`, `SECURITY.md`, `ACCESSIBILITY.md`, `EVALS.md`, `LIMITATIONS.md` oluştur. Reproducible source ve optional Linux binary/Flatpak release hazırla. Clean VM/container'da bağımlılık ve kurulum testi yap. Hesap, crate adı ve packaging izin veriyorsa crates.io'da yayınla; Flathub onayını beklemek zorunda değilsin. `0.1.0` version tag, release note, checksum ve install instruction hazırla. Bütün MIT/third-party license notice'larını koru. Submission öncesinde public repo veya onaylı erişilebilir paket sun; önce bütün secret'ları temizle.
- 60 saniyelik video: 0–5s sıradan chat ile native GTK çıktısının karşılaştırılması; 5–17s gerçek model stream'i + source ve görünür widget'lar; 17–28s yeni control'ler eklenirken yazmaya devam edilmesi ve focus'un korunması; 28–39s gerçek inventory mutation ve chart update; 39–47s theme switch, resize, keyboard/accessibility; 47–54s GTK Inspector ve SDK embed; 54–60s ölçülmüş conformance, coverage, streaming metriği ve repo URL. Live/replay etiketleri doğru olmalı; sayı veya latency uydurma. Altyazılar İngilizce ve okunabilir olmalı. İsteğe bağlı uzun teknik demo linki ekle.
- Proje adı, one-liner, Renderer track, erişilebilir repo/package linki ve yaklaşık bir dakikalık video ile submission hazırla. Güncel kurallardaki sosyal medya post/tag/verification gereksinimlerini doğrula. Godot submission materyallerinden ayrı tut. Teslim edilen URL'leri oturum kapalıyken kontrol et. Bütün yerel teslim materyallerini bu oturumda hazırla; dış yayınlama ve gerçek submission kullanıcı onayı gerektirir. Katılımı üçüncü taraf onayına veya upstream merge'e bağımlı kılma.

## 10. Kesintisiz gece oturumu — çalışma sırası ve tamamlanma kontratı

Bu bir günlük sprint veya küçük MVP planı değildir. Bütün Phase 0–7 görevleri **aynı kesintisiz coding-agent oturumunda** sırasıyla tamamlanmaya çalışılacaktır. Sabah amaç, kullanıcının çalıştırıp inceleyebileceği release candidate ve kanıt dosyalarını bulmasıdır. Takvim günü beklemek, ilk demo sonrası durmak veya kullanıcıdan her phase için ayrı onay istemek yoktur. Gerçek tamamlanma; ortam, erişim, testler ve agent kapasitesine bağlıdır. Saat veya görev sayısı başarı iddiası için ölçüt değildir.

### Execution contract

- [ ] Bootstrap ve environment: `pwd` ve `git rev-parse --show-toplevel` ile mevcut yerel repository kökünü doğrula; `OPENUI_GTK_OVERNIGHT_PLAN_TR.md` dosyasını bu köke kaydet. Bütün nihai çıktıları bu repository altında oluştur. Git durumu, toolchain, disk, RAM, CPU, GTK, Xvfb, D-Bus, ffmpeg, network ve bağımlılıkları doğrula. Kullanıcı değişikliklerini koru.
- [ ] `STATUS.md`, `TASKS.md`, `docs/DECISIONS.md`, `artifacts/` ve `scripts/` oluştur. Bu planın bütün maddelerini numaralı görev olarak takip et. Durumlar `pending`, `in_progress`, `passed`, `partial`, `blocked` olsun.
- [ ] Önce minimum çalışan native vertical slice, sonra bütün spec kapsamı, gerçek interactions, gelişmiş widget'lar, optimizasyon, güvenlik, demolar, packaging ve release.
- [ ] Her göreve başlarken acceptance testini tanımla. Uygulamadan sonra test et; hata varsa kök nedeni çöz. Geçen bir milestone'dan sonra durma, sıradakine otomatik geç.
- [ ] Bağımsız işler için agent'ın desteklediği subagent/worktree mekanizmasını kullanabilirsin. Ortak public API ve registry contract'ını önce sabitle. Aynı dosyada birden fazla eşzamanlı edit yapma. Son entegrasyon ve testlerden ana agent sorumludur.
- [ ] Uzun işlemleri uygun kaynak sınırlarıyla çalıştır. Tüm gece tek bir build, dependency download, test veya ağ çağrısında bekleme; timeout ve teşhis çıktıları kullan. Aynı hatayı körü körüne tekrar etme.
- [ ] Context compaction veya yeniden başlatma olursa `STATUS.md` ve `TASKS.md` dosyalarından devam et. Son geçen test, başarısız komut, açık dosyalar, kalan görevler ve mevcut Git durumu kayıtlı olmalı.
- [ ] Yalnızca bağımsız veya gerçekten dış erişime bağlı blocker'larda ilgili görevi `blocked` olarak işaretle ve etkilenmeyen görevlere geç. Temel runtime correctness bozuksa önce onu çöz; hatalı temelin üstüne sahte demo kurma. Model API anahtarı, remote publish, login, insanın görsel değerlendirmesi gibi işlemler eksikse yerel alternatif ve inceleme talimatı üret.
- [ ] Bütün core görevler geçene kadar önce P0 ve spec'in zorunlu P1 öğeleri; sonra kalan P1; ardından mümkün olan P2 ve kalite iyileştirmeleri. P2 başlatmak için P0'daki gerçek regresyonların giderilmiş olması gerekir.
- [ ] Son iterasyonda yeni özellik eklemeyi bırak, tüm testleri temiz bir ortamda tekrar çalıştır, release paketi hazırla, evidence manifest oluştur ve açık problemleri raporla. Bitmemiş işleri tamamlanmış sayma.

| Milestone | Çıktı | İlerleme koşulu |
|---|---|---|
| M0 | Runtime spike, pinlenmiş spec, workspace | Native input/state/tool roundtrip |
| M1 | SDK, layout, registry, text ve theme | Gallery ve stable key smoke |
| M2 | Forms, actions, queries, mutations | Native interactions ve güvenlik |
| M3 | Tam component/function kapsamı | Coverage ledger, test edilmiş davranışlar |
| M4 | Incremental reconciliation, fuzz, benchmark | State korunumu ve doğru final tree |
| M5 | A11y, security, CI ve clean host | Testler ve reproducible setup |
| M6 | Workbench, gerçek host examples | Offline end-to-end walkthrough |
| M7 | Release candidate, docs, capture, submission draft | Final verification ve evidence manifest |
| M8 | İleri kalite döngüsü | Kalan gerçek eksiklerin düzeltilmesi ve yeniden test |

**P0:** Native SDK, pinned spec, core runtime ve gerçek widget interaction'ları, incremental rendering, dürüst coverage, başarılı testler, çalıştırılabilir paket ve demo.

**P1:** Interactive table cells, chart/SVG, keyboard/Orca, benchmark, crate packaging, gerçek host örnekleri ve görsel parity. Sabitlenen spec'in gerektirdiği P1 öğeleri zorunludur.

**P2:** Ek theme, Flatpak paketi, doğrulanabilir cross-platform build, upstream integration PR taslağı, kapsamlı TeX, ek gerçek entegrasyonlar. Ana işler biterse bunları da yap. Dış yayın ve kullanıcı hesabı işlemleri ayrı onaya tabidir.

## 11. Coding agent çalışma kuralları

Bu planı projenin temel referansı olarak kullan. Başlangıçta repo'yu, mevcut çalışmaları, bağımlılıkları ve ortamı incele; kullanıcının mevcut çalışmasının üzerine yazma. İngilizce `STATUS.md` oluştur: mevcut phase, commit, tamamlanan görevler, blocker'lar, gerçekten çalıştırılmış testler ve sonuçları, sıradaki görevler.

Her phase için: en küçük uçtan uca çalışan parçayı implemente et, ilgili testleri çalıştır, regression case ekle, kanıtları güncelle ve yalnızca yetki verilmişse mantıksal commit'ler oluştur. Sırf estetik için büyük refactor yapma. Belgelenmiş bir blocker'ı çözmedikçe phase ortasında dependency sürümü değiştirme. Kullanıcının izni olmadan publish, deploy, submit, credit harcama veya push yapma. Bütün kodu ve nihai artifact'leri mevcut yerel repository'ye kaydet; geçici klasörlerde bırakma. Yeni remote/repository oluşturma veya değiştirme. Oturum sonunda repository yolunu ve `git status --short` çıktısının özetini raporla. Key'leri asla paylaşma ya da recording'e yazma.

Her phase sonunda çalıştırılabilir offline example korunmalı. Gate sağlanmadan kapsamı genişletme; önce temel nedeni düzelt. Bir gereksinim mümkün değilse gizlemek yerine `partial` olarak işaretle ve nedenini açıkla. Bütün repository çıktıları için Phase 0 öncesindeki İngilizce dil kuralını uygula. Bu Türkçe plan tek istisnadır; release dokümantasyonu ve STATUS.md İngilizce kalır.

## 12. Ayrıntılı implementation backlog — yalnızca iskelet değil gerçek davranış

Aşağıdaki görevler önceki phase'leri ayrıntılandırır; onların yerine geçmez. Upstream imzaları otoritedir, burada adı geçen her örnek API tasarım önerisidir. Tamamlama ölçütü işleyen kod + test + ölçülebilir kanıttır.

### M0 — bootstrap, upstream ve ilk uçtan uca akış

- [ ] Rust stable ve MSRV kararını `rust-toolchain.toml` ve Cargo metadata ile sabitle. Host'taki GTK sürümünden daha yüksek feature flag açma. `pkg-config --modversion gtk4 libadwaita-1` çıktısını kaydet; GTK-only build ve `adwaita` feature build'i ayrı test et.
- [ ] Tek komutla geliştirici ortamını kontrol eden `scripts/check-env.sh`, bağımlılıkların kurulum talimatı ve headless test wrapper hazırla. Yetki gerektiren sistem kurulumlarını otomatik zorlamadan mevcut izinlerle çalış; gerekirse container veya kullanıcı dizini alternatifini dene.
- [ ] Upstream fixture'ların dosya hash'lerini kaydet. Yeni testler ayrı dizinde olmalı. `LibrarySpec` içindeki root, `$defs`, functions, actions, properties, required, default, binding, enum ve slot tiplerini programatik olarak listele.
- [ ] Runtime adapter için proof: batch parse, streaming parse, incomplete node, patch merge, state defaults, `Set`, `Reset`, `Run`, tool result delivery, unknown component, error diagnostic. Her biri minimal testli olsun.
- [ ] Rust portunun eksik özellikleri için doğrudan kaynak kontrolü yap. Runtime tree source identity vermiyorsa gerçek AST/statement ID veya doğrulanabilir occurrence mapping kullan. Widget text hash'i stable key olarak kullanılmasın.
- [ ] Prompt generator yoksa pinlenmiş spec'ten deterministic signature/prompt oluştur; mevcut upstream prompt üreticisini lisanslı biçimde kullanmak daha doğruysa onu seç. Generated prompt ve fixtures değişince CI farkı göstersin.
- [ ] `OpenUiView` lifecycle smoke: yarat, mount, stream, interact, finish, patch, reset, destroy; iki bağımsız view aynı state'i paylaşmasın.

### M1 — native widget registry, layout ve theme

- [ ] Registry için component name → typed factory; `create`, `update`, `mount_children`, `dispose`, accessibility ve optional measure sözleşmesi. Custom component için örnek `StatusPill` veya `ResourceMeter`; runtime spec'e ekleme ve host callback testi.
- [ ] Widget key type'ı component instance, source reference ve repeated item occurrence'ı ayırt etsin. Stable sibling insertion, reorder, conditional rendering, shared reference, root replacement ve type replacement testleri.
- [ ] Layout: gap/padding, horizontal/vertical expand, min/max dimensions, cross-axis alignment, justification, wrapping, grid columns ve breakpoint, empty children, long text, nested scrollers. Native layout manager kısıtları varsa özel GTK layout manager veya uyumlu composition kullan.
- [ ] `Col`, `Row`, `Box`, `Grid`, `Card`, `Spacer`, `Divider`, `List`, `ListItem`, `Carousel`, `Popover` bütün declared prop'larıyla kontrol edilsin. Carousel keyboard navigation, focusable page ve native scroll/snap davranışı içersin.
- [ ] `Text`, `Title`, `Caption`, `Label`, `Badge`, `Quote`, `Code`, `Link`: wrapping, ellipsis, max lines, font sizes, semantic colors, bold/italic/strike, selectable text, escaped markup, icon fallback ve clipboard policy. Link click host'a event olarak iletilsin, güvenlik kontrolünü atlamasın.
- [ ] Semantic CSS token'ları; light/dark, accent, destructive/success/warning, surface, radius, spacing ve typography. Scoped CSS class'ları kullan, host uygulamasının global stilini bozma. Theme değişimi native widget kimliğini ve bound state'i korusun. System theme follow ve explicit override ayrı test.
- [ ] Gallery spec'ten üretilsin; her component için normal, optional/default, edge, nested, dark/light örnekleri. Demo component'leri sadece gallery için hardcode etme; gerçek renderer path'ini kullan.

### M2 — reactive state, input ve effects

- [ ] `Input`, `TextArea`, `Select`, `Slider`, `Checkbox`, `RadioGroup`, `SegmentedControl`, `DatePicker`, `Timer`, `Form`, `Button`, `IconButton`, `Pressable` ve güncel spec'teki ek bileşenlerin prop matrix'ini tamamla.
- [ ] Entry/text view IME composition, Unicode, caret, text selection, input validation; select option identity, dropdown açıkken unrelated update; slider min/max/step ve numeric state; checkbox/radio required ve disabled; date picker bounds, leap day; timer pause/resume/reset, view teardown.
- [ ] Native action plan execution `@Set`, `@Reset`, `@Run`, `@ToAssistant`, `@OpenUrl` ve pinlenmiş spec'teki diğer aksiyonları doğru sırayla uygulasın. Host-defined action'lar kayıtlı handler üzerinden çalışsın. Clipboard/URL dış etkileri kontrollü host policy kullansın.
- [ ] Form submit yalnızca valid değerlerle payload üretsin; required, length, email, number, min/max ve spec'in diğer validation kuralları. Enter ve Space gibi tuşlarla yanlış duplicate event tetiklenmesin. Input'ların modelden gelen değişikliklerinde signal guard kullan.
- [ ] Query lifecycle: initial/default, loading, success, error, refresh, polling (spec destekliyorsa), dependency changes, in-flight cancellation. Mutation lifecycle: idle, pending, success/error; result binding ve query invalidation. Stale callback'ler generation ID ile filtrelensin; aynı request iki kez tamamlanmasın.
- [ ] Host API `register_tool` için typed input, timeout, async completion, cancellation, concurrency limit, allowlist ve structured error. Runtime eval sırasında GTK borrow tutulurken callback çalıştırma. Farklı view'ların tool result'ları karışmasın.
- [ ] L2 fixture runner GTK üzerinden gerçek signal/value/event yolunu kullansın. UI'yi doğrudan state yazarak taklit etme. En az bir test gerçek keyboard/mouse event walkthrough içersin; headless signal testinden ayrı raporla.

### M3 — ileri bileşenlerde tam davranış ve görsel kalite

- [ ] Table: type-aware sorting, ascending/descending, column header, empty table, null value, text wrapping, selectable rows, interactive buttons/inputs/badges, custom cell factory. Stable row key ile reorder sonrası binding doğru row'a bağlı kalsın. `setup/bind/unbind/teardown` lifecycle ve virtualization testi.
- [ ] Chart: bütün spec chart türleri, negative values, zero baseline, stacked domain, missing data, sparse labels, compact number formatting, legends, tooltips, responsive sizes, theme colors, animation varsa reduced motion. Numeric calculation'ları UI'dan ayrı pure testlerle doğrula. Accessible data table ekle. Chart update widget replacement gerektirmesin.
- [ ] SVG: primitives, groups, transforms, stroke caps/joins, opacity, viewBox, size units, arc/path syntax, fill rule ve compound holes; clipping upstream kapsamındaysa uygula. Harici URL, script, foreignObject veya DTD kabul etme. Resource bütçesi ve bozuk path testleri. Bilinen şekiller için visual fixture ve bounds testleri.
- [ ] Markdown: CommonMark + upstream destekliyorsa GFM tables/tasks; nested lists, fenced code, inline code, blockquotes, escaping ve link action. Pango markup'ı escape et. HTML içeriğini text olarak güvenle işle. Uzun document ve streaming partial fence testleri.
- [ ] Math: fraction, radical, superscript/subscript, Greek symbols, sums/products, matrices, delimiters ve equation alignment. Seçilen native typesetter'ın gerçek desteğini doğrula. Desteklenmeyen expression için açık fallback; no WebView. Math parsing ve rendering testlerini ayır.
- [ ] Media/resources: local asset resolver, optional HTTP(S) fetch, cached decode, scaling, alt text, loading/error placeholder, duplicate requests coalescing, timeout ve maximum decoded pixels. Host policy dışındaki dosyaları okuma. Demo offline çalışırken network istekleri olmamalı.
- [ ] `Flashcard` ön/arka yüzünde nested component, keyboard activation ve state; `Celebration` deterministic/limited animation ve cleanup; güncel spec'te başka widget varsa aynı kalite standardıyla tamamla.
- [ ] Functions: bütün declared builtin'ler için actual input/output fixture; collections, object paths, numeric operations, aggregate, date/time, text/Unicode ve random/time nondeterminism. Referans ile karşılaştırmada nondeterministic sonuçları sabit clock/RNG veya invariant ile test et; uydurma equality yok. Domain outside spec'i dürüstçe belgele.
- [ ] Coverage generator: her component/prop/function/action için `full`, `partial`, `missing`, test reference, known limitations; manuel başarı tablosu tek kaynak olmasın. Çıktı `docs/COVERAGE.md` + `artifacts/coverage.json`. Güncel spec 50/59'dan farklıysa gerçek sayı.

### M4 — streaming, identity ve frame performansı

- [ ] `push` çağrısında chunk boundary ve UTF-8 decoder ayrı ele alınsın. Multibyte split, CRLF, escaped quote, code fence, duplicate assignment, forward ref, multiline statement ve truncated EOF fixture'ları.
- [ ] Native update pipeline dirty set veya eşdeğer değişiklik analizi kullansın. Unchanged subtree'leri skip et; list reorder yalnızca gerekli child move'larını uygulasın. Key collision diagnostic, widget type replacement ve cleanup testleri.
- [ ] Input focus/caret/selection, IME, scroll, expanded row, open popup, slider drag, table row selection ve timer state için partial updates + finish + patch + theme değişimi regression'ları. Spec gereği değişen state ile unrelated update ayrımı test edilsin.
- [ ] Coalescing ve frame scheduler: at-most-one scheduled apply, ordered stream generation, bounded queue, cancellation, finish flush, no stale redraw. Backpressure testinde hiçbir semantic delta kaybolmasın; yalnızca gereksiz ara visual snapshot'lar birleştirilebilir.
- [ ] `finish` için runtime batch finalize ve GTK apply ayrı profil. 2.000 statement stress case'inde main-thread stall'ı ölç. Mümkünse incremental finalize; değilse documented baseline, worker veya frame budget optimizasyonu. `finish` sonrası native tree ve state batch ile aynı olmalı.
- [ ] Fuzz: 10.000+ stream split; farklı seed, unicode, malformed/partial input, cancellation ve edits. Ara state doğrulaması; final normalized tree/state comparison. GTK integration subset ayrıca çalışsın. Hata bulununca input ve seed'i sakla, regression test ekle, tekrar koş.
- [ ] Differential test: pinned reference renderer ve Rust runtime aynı spec/program ile canonical tree ve effect/state sonuçları. Upstream farklarını gizleme; normalizasyon farkı ve semantic mismatch ayrımı.
- [ ] Benchmark baseline: naïve rebuild-all vs keyed renderer; 20/200/2000 statements flat/nested; normal form/chart/table ve 60 tokens/s replay. Isınma ve tekrar sayısını kaydet. Ölçümler p50/p95/p99/max, first useful widget, total settle, widget create/update/destroy, CPU/RSS, frame deadline misses. Live model latency ayrı. Normal workload p95 <8 ms hedef, test edilmemiş sonuç yok.
- [ ] Memory lifecycle: 100+ view create/destroy ve stream/reset cycle; dangling source, timer, signal, request ve resource cache kontrolü. RSS tek başına leak kanıtı değildir; heap/instance ölçümü veya uygun profiler ile destekle.

### M5 — güvenlik, erişilebilirlik ve ürün kalitesi

- [ ] Host tool schema/allowlist, unknown tool, unauthorized mutation, duplicate click, timeout, stale callback, cancelled session, failed validation, malicious input ve cross-view isolation testleri. Demo DB mutation'ları yalnızca demo verisiyle sınırlı.
- [ ] Parser/evaluation/input limitleri: source bytes, statement count, node count, nesting depth, list size, work steps, image bytes/pixels, network concurrency. Limit aşıldığında diagnostic ve güvenli fail; crash/OOM önleme. Limitler configurable fakat güvenli default olmalı.
- [ ] URI/path policy, resource loading, SVG/markup injection, secret redaction, API key log kontrolü. Default no arbitrary filesystem/network. Modelin ürettiği Rust, shell, JavaScript veya CSS'i execute etme. GTK CSS yalnızca renderer'ın kontrol ettiği token'lardan.
- [ ] GTK accessible names/roles/relations, form error feedback, keyboard tab order, activation, high contrast, scale, RTL/Unicode, chart/table alternatifleri. Orca kurulumu veya desktop erişimi yoksa gerçek manual test'i `blocked` olarak bırak; otomatik a11y assertions ve `docs/ACCESSIBILITY.md` checklist üret.
- [ ] Real visual capture: light/dark, 800/1280/1920 genişlik, 100/150/200% ölçek ve boş/hata/loading state'leri. Görselleri incele; clipped labels, overlap, yanlış spacing ve kötü contrast düzelt. Aynı programı upstream renderer ile karşılaştır ve farkları belgeye yaz.
- [ ] CI workflows: fmt, clippy, tests, GTK under Xvfb, full fuzz, release build, rustdoc, dependency/license checks. GitHub erişimi yoksa komutları yerel çalıştır ve workflow'u `not run remotely` olarak raporla. GitHub Actions sonucu uydurma.
- [ ] SDK package dry-run ve temiz örnek host build: demo crate olmadan import, own spec, custom widget, tool registration, push/finish, minimal install. Rustdoc public items, examples, error types ve lifecycle. Test edilen GTK/OS sürümlerini belirt.

### M6 — showcase ve gerçek entegrasyonlar

- [ ] Workbench UI: native Adwaita header bar, gallery/live/recordings sekmeleri, source editor/stream viewer, generated surface, collapsible inspector, status bar ve diagnostics. Host shell statik olabilir; generated surface tamamen OpenUI üzerinden render edilir. Copy source, reset, pause/resume replay, speed, cancel, theme, inspector toggle gerçekten çalışsın.
- [ ] Inspector: native widget type, instance key, source statement varsa mapping, changed props, state snapshot, effect history (redacted), create/reuse counts, latency metrics ve selected node highlight. GTK Inspector ile aynı native tree doğrulanabilir olsun. Veriler hardcoded olmasın.
- [ ] Inventory: seed edilmiş SQLite DB, list/search/filter/restock/update query/mutation, stock validation, transaction ve refresh. Prompt ve kayıt farklı kombinasyonlarla çalışsın. `before`/`after` DB assertion ve restart persistence testi. Reset yalnızca demo DB'yi etkilesin.
- [ ] System inspector: actual CPU/RAM/disk/process read-only data, chart/filters, dynamic interface; host'tan açık izin yoksa hassas process command line veya environment gösterme. Synthetic fallback varsa açık etiket. Sistem mutasyonu yok.
- [ ] Üçüncü host: notes/task board veya issue triage, local demo dataset ile read/write actions, dynamic form ve table. SDK'nın sadece inventory için tasarlanmadığını kanıtla. Mümkünse ayrı örnek crate; başka repo'ya izinsiz değişiklik yok.
- [ ] Minimum host: 20–40 satırlık örnek, direct program + stream, optional custom widget example. SDK ile Workbench bağımsız. En az iki bağımsız generated program aynı registry ile render olsun.
- [ ] Replay format: raw chunk, timestamp, optional model ID, final hash, prompt, live/manual provenance. Gerçek model kaydı yoksa `authored fixture` olarak etiketle; replay'i canlı model cevabı gibi gösterme. Offline mode API key gerektirmez.
- [ ] Live SSE transport: arbitrary chunking, error, disconnect, cancellation, timeout, `[DONE]` veya provider-specific done semantics; configurable model/base URL, key redaction. Mock HTTP server ile test; yalnızca kullanıcının yetkilendirdiği endpoint/key/bütçe varsa gerçek call. Live eval için 20–30 request hedefini harcama yetkisi sanma.
- [ ] Multi-model evaluation: izin varsa unseen prompts ile strict clean/usable, expected tools/components, latency ve error classification. Başarısız output'ları gizleme. Key veya quota yoksa local fixture/mocked SSE evidence ve çalıştırma komutlarını hazırla.

### M7 — release candidate ve teslim materyali

- [ ] README'nin üstünde slogan, gerçek native demo GIF, exact quickstart, minimum SDK example, supported versions, spec/streaming evidence ve known limitations. Her dokümantasyon komutunu mümkün olduğu kadar clean host'ta çalıştır.
- [ ] `docs/ARCHITECTURE.md`, `API.md`, `QUICKSTART.md`, `COVERAGE.md`, `BENCH.md`, `SECURITY.md`, `ACCESSIBILITY.md`, `EVALS.md`, `LIMITATIONS.md`, `DECISIONS.md`, `UPSTREAM.md`, `THIRD_PARTY_NOTICES`, `CHANGELOG.md`, `CONTRIBUTING.md`, `RELEASING.md` tamamla. İngilizce.
- [ ] Linux release binary/package, source archive veya crate dry-run; minimum native dependency listesi, checksum ve version. Flatpak manifest/build mümkünse ekle; Flathub submission yapma. Crates.io publish ve remote release kullanıcı onayı olmadan yapma.
- [ ] Demo video otomasyonu: Xvfb/real desktop + uygun capture tool/ffmpeg; 60–90 saniyelik actual app walkthrough, İngilizce caption, native streaming, input preservation, DB update, theme/resize, GTK inspector, gerçek test sonuçları. Live/replay/authored ayrımını görünür tut. API erişimi yoksa dürüst offline video. Video üretilemiyorsa screenshot set, reproducible capture script ve storyboard bırak.
- [ ] `submission/` içinde English `TITLE.md`, `DESCRIPTION.md`, `TECHNICAL_HIGHLIGHTS.md`, `JUDGING_EVIDENCE.md`, `SOCIAL_POST.md`, `VIDEO_SCRIPT.md`, `SUBMISSION_CHECKLIST.md`. Güncel kuralların istediği linkler ve kanıtlar. Godot submission'ı ile ortak demo kullanma. Henüz public URL yoksa placeholder açıkça `TODO` olsun.
- [ ] `artifacts/evidence-manifest.json`: build/commit, spec hash, runtime version, test commands, results, coverage, benchmark, screenshots/video, checksums, actual environment, known blockers. README'deki bütün sayılar buradan doğrulanabilir olsun.
- [ ] Final release review: `git diff --check`, secret scan, license/asset audit, clean checkout benzeri build, SDK example, full fixture+fuzz, GTK interactions, screenshot walkthrough, benchmark, packaging. Gerçek remote push/publish/submit için kullanıcıya açık son adımlar bırak.

### M8 — ana işler geçtiyse ileri geliştirme döngüsü

- [ ] Coverage raporundaki gerçek partial/missing entries'i en yüksek jüri etkisinden başlayarak kapat. Tam CommonMark, component-valued table cells, native math ve SVG compound fill gibi zor özellikleri yarım bırakıp yeni tema ekleme.
- [ ] Profildeki en pahalı üç path'i ölç, optimize et, tekrar aynı corpus'ta ölç. Correctness/fuzz gerilemesi varsa değişikliği düzelt veya geri al. Hızlanmayı yalnızca aynı ortam/baseline ile iddia et.
- [ ] Daha büyük widget tree, repeated view lifecycle, slow network, cancellation race ve uzun session soak testleri. A11y ve internationalization kusurlarını gider.
- [ ] İzinli ortam varsa Wayland/X11, farklı GTK sürümü, optional libadwaita ve GTK-only host testleri. Cross-platform yalnızca gerçek build/run kanıtı varsa destekli olarak listelensin.
- [ ] Flatpak local build, Cargo packaging, custom library authoring example, upstream integration PR taslağı, component parity görüntüleri ve daha iyi demo polish. Dış hizmet onayını bekleyerek durma.
- [ ] Farklı bir görev için bağımsız prompt'tan üretilmiş interface; yeni demo data source ile aynı SDK API'sini kullandığını göster. Hardcoded scenario'lara bağımlılığı azalt.
- [ ] Her ileri iyileştirmeden sonra full regression test ve evidence update. Kullanıcının sabah inceleyeceği stabil release candidate'ı bozma.

## 13. Sabah tesliminde bulunması gereken dosyalar ve rapor

Aşağıdaki yapı hedef teslim envanteridir; yalnızca gerçekten üretilmiş dosyaları completed olarak işaretle. Büyük generated binary/media dosyaları Git'e eklenmek zorunda değil; yerel artifact klasöründe bırakılabilir.

```text
STATUS.md
TASKS.md
README.md
UPSTREAM.md
CHANGELOG.md
crates/openui-gtk/
crates/openui-gtk-demo/
crates/openui-gtk-tests/
examples/hello/
examples/inventory/
examples/system/
examples/custom-component/
specs/
tests/
benches/
scripts/check-env.sh
scripts/test-all.sh
scripts/bench.sh
scripts/capture-demo.sh
scripts/package.sh
docs/COVERAGE.md
docs/BENCH.md
docs/ACCESSIBILITY.md
docs/LIMITATIONS.md
artifacts/evidence-manifest.json
artifacts/coverage.json
artifacts/test-results/
artifacts/benchmarks/
artifacts/screenshots/
artifacts/demo/
dist/
submission/
```

Önerilen giriş komutları (gerçek implementasyonla doğrula, olmayan komutu README'ye ekleme):

```bash
./scripts/check-env.sh
cargo run --locked -p openui-gtk-demo
./scripts/test-all.sh
./scripts/bench.sh
./scripts/package.sh
```

`STATUS.md` son bölümünde İngilizce şu başlıklar olsun: `Release Candidate`, `Completed Work`, `Actual Test Results`, `Measured Performance`, `Specification Coverage`, `Known Limitations`, `Blocked External Tasks`, `How to Run`, `Artifact Locations`, `Next Actions`. Kullanıcıyla final konuşma Türkçe yapılabilir. Başarılı build, test sayıları, ölçülen latency ve native component kapsamını gerçek sonuçlarla yaz. Her blocker için sebep ve tekrar üretme komutu ver. Son durumda repository'nin çalışır olduğunu doğrulayamıyorsan bunu açıkça belirt.

## Referans bağlantıları

- https://www.burnthechat.com/rules/
- https://www.burnthechat.com/leaderboard/
- https://github.com/thesysdev/openui
- https://docs.rs/openui-lang/0.1.1/openui_lang/
- https://docs.rs/crate/openui-lang/0.1.1
- https://github.com/wenod/openui-lang
- https://gtk-rs.org/gtk4-rs/stable/latest/book/
- https://gtk-rs.org/gtk4-rs/stable/latest/book/accessibility.html
- https://gtk-rs.org/gtk4-rs/stable/latest/book/libadwaita.html

**Planın sınırları:** Bu doküman önerilen tasarımdır; implemente edilmiş kod değildir. Yeni proje için bağımlılıklar henüz derlenmemiş ve benchmark çalıştırılmamıştır. Runtime/spec uyumluluğu ve minimum GTK sürümleri Phase 0'da doğrulanmalıdır. Rakip projelerin tam listesi, mağaza onayları ve yarışma sonuçları bilinmemektedir.
