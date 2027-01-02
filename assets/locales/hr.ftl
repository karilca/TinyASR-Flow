# Kartice
tab-dictate = Diktiraj
tab-history = Povijest
tab-scratchpad = Bilježnica
tab-dictionary = Rječnik
tab-snippets = Isječci
tab-insights = Statistika
tab-settings = Postavke

# Radnje
action-start = Pokreni diktat
action-finish-paste = Završi i zalijepi
action-finish-dictation = Završi diktat
action-cancel = Odustani
action-undo = Vrati
action-add = Dodaj
action-new = Nova
action-no = Ne
action-copy = Kopiraj
action-paste = Zalijepi
action-edit = Uredi
action-save = Spremi
action-delete = Obriši
action-dismiss = Zatvori
action-more = Više radnji
action-download = Preuzmi
action-update = Ažuriraj
action-open-release = Preuzmi
action-enable = Uključi
action-retry-in = Pokušaj ponovno: { $lang }
action-recognize-again = Ponovi prepoznavanje
action-show-original = Prikaži izvorni tekst
action-show-final = Prikaži konačni tekst
action-use-original = Vrati izvorni tekst
action-add-to-dictionary = Dodaj u rječnik
action-add-word = Dodaj riječ
action-all-history = Cijela povijest
action-open-history = Otvori povijest
action-open-ai = Otvori Lokalni AI
action-import = Uvezi
action-export = Izvezi
action-new-snippet = Novi isječak
action-new-note = Nova bilješka
action-dictate-note = Diktiraj u bilješku
action-insert-last = Umetni zadnji diktat
action-check = Provjeri
action-check-now = Provjeri sada
action-test = Provjeri
action-stop = Zaustavi
action-change = Promijeni
action-type-shortcut = Upiši ručno
action-run = Pokreni
action-back = Natrag
action-next = Dalje
action-skip = Preskoči
action-finish = Završi
action-erase = Obriši sve…
action-erase-now = Obriši sve

# Stanje
status-ready = Spremno
status-recording = Snimanje
status-writing = Pišem tekst
status-transcribing = Pišem tekst
status-auto-language = Jezik se prepoznaje sam
status-ai-cleaning = Dotjerujem tekst
status-transform = Pokrećem uputu

# Obavijesti
notice-cancelled = Diktat je otkazan.
notice-recovered =
    { $n ->
        [one] Pronađena je { $num } nedovršena snimka
        [few] Pronađene su { $num } nedovršene snimke
       *[other] Pronađeno je { $num } nedovršenih snimki
    }
notice-recovered-rest = iz prošlog rada.
notice-no-tray = Govor je smanjen. Na ovom sustavu nema trake za ikone, pa prozor ostaje na popisu da diktat radi.
error-paste = Tekst nije zalijepljen. Spremljen je u povijesti.
error-model-missing = Nedostaje model za { $lang }. Bez njega diktat ne može početi.
error-lid-missing = Prepoznavanje jezika još nije spremno. Njegov model nije preuzet.
error-read-recording = Snimka se ne može otvoriti. { $error }
error-recognition = Prepoznavanje nije uspjelo. Snimka je spremljena u povijesti. ({ $error })
error-download = Preuzimanje za { $lang } nije uspjelo. { $error }
error-command = Glasovna naredba nije uspjela. { $error }
error-command-needs-ai = Glasovna naredba treba lokalni AI. Uključite ga u Postavkama.
error-hotkeys = Prečaci ne rade. { $error }
error-microphone = Mikrofon se ne može uključiti. { $error }
warning-limit = Još jedna minuta. Snimanje staje nakon 20 minuta.
warning-ai-fallback = AI nije uspio. Zalijepljen je običan tekst.
warning-preview-slow = Pregled uživo je isključen. Računalo ga ne stiže pratiti.

# Plutajuća traka
pill-processing = Pišem tekst
pill-cancelled = Diktat otkazan
pill-time-left = još { $time }

# Zajednički natpisi
label-today = Danas
label-yesterday = Jučer
label-search = Traži
label-nothing-found = Nema rezultata.
label-language = Jezik
label-other-language = Drugi jezik
label-not-saved = Još nije spremljeno
label-original-text = Izvorni tekst
label-unknown-app = Ostalo
label-dictation-language = Jezik diktata
label-last-dictation = Zadnji diktat
label-earlier-today = Ranije danas
label-preview-note = · okvirni tekst, konačni može biti drukčiji
confirm-no-undo = Ne može se vratiti.
key-esc = Esc
date-short = { $day }. { $month }
date-long = { $day }. { $month } { $year }.
month-1 = siječnja
month-2 = veljače
month-3 = ožujka
month-4 = travnja
month-5 = svibnja
month-6 = lipnja
month-7 = srpnja
month-8 = kolovoza
month-9 = rujna
month-10 = listopada
month-11 = studenoga
month-12 = prosinca
count-words =
    { $n ->
        [one] { $num } riječ
       *[other] { $num } riječi
    }

# Diktiraj
dictate-hold = Držite { $keys } i govorite
dictate-release = Kad pustite tipke, tekst se zalijepi ondje gdje je pokazivač.
dictate-or-double-tap = ili dvaput pritisnite prečac za diktat bez držanja tipki
dictate-or-hands-free = ili pritisnite { $keys } za diktat bez držanja tipki
dictate-listening = Slušam

# Povijest
history-search-hint = Traži po tekstu ili aplikaciji
history-suggest = Zapisivati { $write } kad se čuje „{ $heard }”?
history-audio-kept = Snimka je spremljena, ništa nije izgubljeno.
history-audio-gone = Snimka više ne postoji.
history-interrupted = Snimka iz prekinutog rada
history-empty-title = Ovdje će biti vaši diktati
history-empty-text = Držite { $keys } u bilo kojoj aplikaciji i recite rečenicu.
badge-failed = Nije prepoznato
badge-recovered = Oporavljeno

# Bilježnica
notes-first-title = Bilješka
notes-new-title = Nova bilješka
notes-untitled = Bez naslova
notes-hint = Pišite ili diktirajte…
notes-saved = Spremljeno
notes-not-saved = Nije spremljeno
notes-delete-title = Obrisati bilješku „{ $name }”?

# Rječnik
dict-intro = Nazivi i riječi koje Govor mora pisati točno ovako.
dict-write-as = Zapiši kao
dict-write-hint = Međimurje
dict-heard-as = Kad se čuje
dict-heard-note = (više oblika odvojite zarezom)
dict-heard-hint = međimurija, medimurje
dict-col-write = Zapisuje se
dict-count =
    { $n ->
        [one] { $num } stavka. Prve 64 pomažu i pri samom prepoznavanju govora.
        [few] { $num } stavke. Prve 64 pomažu i pri samom prepoznavanju govora.
       *[other] { $num } stavki. Prve 64 pomažu i pri samom prepoznavanju govora.
    }
dict-empty-title = Naučite Govor vaše riječi
dict-empty-text = Dodajte prezime, mjesto ili naziv koji se često krivo zapiše.
dict-file-kind = CSV datoteka
dict-file-name = govor-rjecnik.csv
dict-file-error = Datoteka se ne može koristiti: { $error }
dict-exported = Rječnik je spremljen u datoteku.
dict-imported =
    { $n ->
        [0] Nema novih riječi. Sve iz datoteke već je u rječniku.
        [one] Dodana je { $num } nova riječ.
        [few] Dodane su { $num } nove riječi.
       *[other] Dodano je { $num } novih riječi.
    }

# Isječci
snippet-trigger = Kad izgovorite
snippet-trigger-hint = moj potpis
snippet-body = Govor upiše točno ovo
snippet-note = AI ne mijenja isječke. Prijelomi redaka ostaju.
snippet-empty-title = Jedna riječ, cijeli tekst
snippet-empty-text = Spremite potpis ili adresu i umetnite ih glasom.
snippet-delete-title = Obrisati isječak „{ $name }”?

# Statistika
insights-saved = Diktiranje vam je uštedjelo { $time } tipkanja.
insights-so-far = Do sada ste izdiktirali { $words }.
insights-daily = Riječi po danu, zadnjih 14 dana
insights-apps = Gdje najviše diktirate
insights-note = Računa se samo na ovom računalu. Usporedba je s tipkanjem od 40 riječi u minuti.
insights-empty-title = Ovdje će biti vaša statistika
insights-empty-text = Nakon prvog diktata vidjet ćete koliko ste tipkanja uštedjeli.
unit-words =
    { $n ->
        [one] riječ
       *[other] riječi
    }
unit-dictations =
    { $n ->
        [one] diktat
       *[other] diktata
    }
unit-wpm =
    { $n ->
        [one] riječ u minuti
       *[other] riječi u minuti
    }
unit-streak =
    { $n ->
        [one] dan zaredom
       *[other] dana zaredom
    }

# Postavke
settings-general = Općenito
settings-sound = Mikrofon i zvuk
settings-microphone = Mikrofon
settings-shortcuts = Prečaci
settings-languages = Jezici
settings-cleanup = Čišćenje teksta
settings-styles = Stilovi
settings-ai = Lokalni AI
settings-privacy = Privatnost
settings-live-preview = Pregled uživo

general-look = Izgled
general-ui-language = Jezik sučelja
general-theme = Tema
general-theme-note = Prati temu sustava ili odaberite jednu.
theme-system = Sustav
theme-light = Svijetla
theme-dark = Tamna
general-idle-bar = Tanka traka u mirovanju
general-idle-bar-note = Mala oznaka pri dnu zaslona kad ne diktirate.
general-startup = Pokretanje i ažuriranja
general-autostart = Pokreni sa sustavom
general-autostart-note = Govor se otvara skriven i čeka prečac.
general-updates = Provjeravaj ažuriranja
general-version = Instalirana je verzija { $version }.
general-memory = Memorija
general-unload = Oslobodi govorne modele
general-unload-note = Kad Govor miruje, memorija se vraća računalu.
general-unload-after = nakon { $n } min
general-unload-never = nikad
update-disabled = Provjera ažuriranja je isključena.
update-checking = Provjeravam…
update-available = Dostupna je nova verzija { $version }.
update-none = Imate najnoviju verziju.
update-failed = Provjera nije uspjela. Provjerite internetsku vezu i pokušajte ponovno.

mic-note = Popis se osvježava kad ga otvorite.
mic-default = Zadani mikrofon sustava
mic-missing = Odabrani mikrofon nije priključen
mic-test = Provjera mikrofona
mic-test-idle = Provjerite čuje li vas Govor.
mic-test-note = Recite nešto. Crte se moraju pomicati.
mic-heard = Dobro vas čujem
sound-title = Zvuk
sound-chime = Zvuk na početku i kraju
sound-chime-note = Kratak signal kad snimanje počne i završi.

shortcut-hold = Diktiraj dok držim
shortcut-hold-note = Pustite tipke za kraj.
shortcut-double = Dvostruki pritisak za diktat bez držanja
shortcut-double-note = Isti prečac, pritisnut dvaput.
shortcut-hands-free = Diktat bez držanja tipki
shortcut-hands-free-note = Jednom za početak, jednom za kraj.
shortcut-command = Glasovna naredba
shortcut-command-note = Mijenja označeni tekst prema onome što kažete.
shortcut-paste = Zalijepi zadnji diktat
shortcut-language = Promijeni jezik
shortcut-press = Pritisnite novi prečac…
shortcut-type-hint = Ctrl+Alt+K
shortcut-taken = već koristi „{ $name }”. Odaberite drugi prečac.
shortcut-unsupported = ne može biti prečac. Spojite Ctrl ili Alt sa slovom, razmaknicom ili tipkom F1 do F12.
shortcut-mouse-note = Može i dodatna tipka miša. Na Waylandu rade samo prečaci s tipkovnice. Tipku Super ili Win upišite ručno.

languages-yours = Vaši jezici
languages-detect = Sam prepoznaj jezik
languages-detect-note = Govor bira između jezika koje ste uključili.
languages-add = Dodaj jezik
languages-search = Traži jezik
languages-refresh = Osvježi popis jezika
languages-same-model = Isti model kao { $lang }
languages-no-list = Popis jezika još nije preuzet. Spojite se na internet i osvježite ga.
language-downloading = Preuzimanje, { $n } %
language-missing = Model još nije preuzet.
language-update = Dostupan je noviji model.
language-active = Sada diktirate na ovom jeziku.
language-use-now = Diktiraj na ovom jeziku
language-remove = Ukloni s popisa
variant-standard = Osnovni
variant-latn = Latinica
variant-cyrl = Ćirilica
variant-deva = Devanagari
variant-arab = Arapsko pismo
variant-latin-russian = Latinica, ruski
variant-br = Brazil
variant-pt = Portugal
variant-eg = Egipat
variant-gb = Ujedinjeno Kraljevstvo
variant-us = SAD

cleanup-amount = Koliko dotjerati tekst
cleanup-none = Ništa
cleanup-none-note = Točno ono što je prepoznato.
cleanup-light = Lagano
cleanup-light-note = Miče glasove poput „hm” i sređuje razmake.
cleanup-medium = Srednje
cleanup-medium-note = Uz to ispravlja gramatiku i vaše ispravke u hodu.
cleanup-high = Jako
cleanup-high-note = Uz to blago skraćuje rečenice, bez promjene značenja.
badge-needs-ai = traži lokalni AI
cleanup-ai-off = Lokalni AI je isključen, pa se tekst čisti samo lagano.
cleanup-live = Dok govorite
cleanup-preview-note = Okvirni tekst pojavljuje se tijekom diktata.
cleanup-low-cpu = Štedi procesor
cleanup-low-cpu-note = Pregled se osvježava rjeđe.
cleanup-enter = Naredba „pritisni enter”
cleanup-enter-note = Kad je izgovorite na kraju, Govor pritisne Enter.

styles-intro = Kako AI dotjeruje tekst, ovisno o tome gdje pišete.
styles-apps = Aplikacije
styles-ai-off = Stilovi rade tek kad je uključen lokalni AI.
styles-gnome-note = GNOME na Waylandu ne otkriva aktivnu aplikaciju, pa ondje vrijedi zadani stil.
style-plain = Neutralno
style-formal = Službeno
style-casual = Opušteno
style-very-casual = Vrlo opušteno
group-code = Uređivači koda
group-code-apps = VS Code, JetBrains, Zed
group-terminal = Terminali
group-terminal-apps = Konsole, kitty, PowerShell
group-ai = AI razgovori
group-ai-apps = ChatGPT, Claude, Ollama
group-email = E-pošta
group-email-apps = Thunderbird, Outlook
group-work = Poslovne poruke
group-work-apps = Slack, Teams, Zulip
group-personal = Osobne poruke
group-personal-apps = WhatsApp, Signal, Discord

ai-enable = Dotjeruj tekst lokalnim AI-jem
ai-enable-note = Tekst ostaje na ovom računalu. Ako AI zakaže, zalijepi se običan tekst.
ai-model = Model
ai-pick-model = Odaberite model
ai-server = Poslužitelj
ai-not-checked = Veza još nije provjerena.
ai-checking = Provjeravam vezu…
ai-connected = { $server } radi, { $models }
ai-offline = { $server } se ne javlja. Pokrenite ga pa provjerite ponovno.
ai-models =
    { $n ->
        [one] { $num } model
       *[other] { $num } modela
    }
ai-advanced = Napredno
ai-advanced-note = Adresa { $url } · udaljeni poslužitelj { $remote }
ai-remote-on = uključen
ai-remote-off = isključen
ai-address = Adresa poslužitelja
ai-address-note = Ollama, LM Studio ili drugi lokalni poslužitelj.
ai-remote = Dopusti udaljeni poslužitelj
ai-remote-note = Tekst diktata tada odlazi preko mreže.
ai-remote-warning = Adresa nije na ovom računalu. Tekst diktata šalje se preko mreže.
ai-remote-blocked = Adresa nije na ovom računalu, pa je Govor ne koristi dok to ne dopustite u odjeljku Napredno.
transforms-title = Transformacije
transforms-note = Označite tekst u bilo kojoj aplikaciji pa pokrenite uputu.
transform-name = Naziv
transform-instruction = Uputa
transform-hint = Skrati na tri rečenice i zadrži najvažnije.
transform-polish = Dotjeraj
transform-polish-note = Poboljšaj jasnoću i pravopis, zadrži značenje i jezik.
transform-prompt = Pretvori u AI upit
transform-prompt-note = Preoblikuj tekst u jasan upit za AI pomoćnika.

privacy-note = Zvuk i tekst ostaju na ovom računalu. Nema računa ni praćenja.
privacy-history = Čuvaj povijest
privacy-history-note = Stariji se diktati sami brišu.
retention-never = ne čuvaj
retention-day = 24 sata
retention-month = 30 dana
retention-forever = zauvijek
privacy-audio = Zadrži zvučne snimke
privacy-audio-note = Inače se snimka briše čim diktat uspije.
privacy-erase-title = Brisanje
privacy-erase = Obriši sve podatke
privacy-erase-note = Povijest, rječnik, isječke, bilješke, snimke i postavke. Ne može se vratiti.
privacy-erase-confirm = Obrisati sve podatke?

# Prvo pokretanje
first-mic-title = Čujemo li vas?
first-mic-text = Odaberite mikrofon i recite nešto.
first-lang-title = Koje jezike govorite?
first-lang-text = Modeli se preuzmu jednom i rade bez interneta.
first-lang-more = Ostale jezike možete dodati kasnije u Postavkama.
first-try-title = Recite prvu rečenicu
first-try-hint = Ovdje će se pojaviti vaš tekst.
first-try-done = Radi. Spremni ste.
