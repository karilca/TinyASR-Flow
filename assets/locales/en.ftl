# Tabs
tab-dictate = Dictate
tab-history = History
tab-scratchpad = Notes
tab-dictionary = Dictionary
tab-snippets = Snippets
tab-insights = Statistics
tab-settings = Settings

# Actions
action-start = Start dictation
action-finish-paste = Finish and paste
action-finish-dictation = Finish dictation
action-cancel = Cancel
action-undo = Undo
action-add = Add
action-new = New
action-no = No
action-copy = Copy
action-paste = Paste
action-edit = Edit
action-save = Save
action-delete = Delete
action-dismiss = Close
action-more = More actions
action-download = Download
action-update = Update
action-open-release = Download
action-enable = Turn on
action-retry-in = Try again: { $lang }
action-recognize-again = Recognize again
action-show-original = Show original text
action-show-final = Show final text
action-use-original = Restore original text
action-add-to-dictionary = Add to dictionary
action-add-word = Add a word
action-all-history = Full history
action-open-history = Open history
action-open-ai = Open Local AI
action-import = Import
action-export = Export
action-new-snippet = New snippet
action-new-note = New note
action-dictate-note = Dictate into note
action-insert-last = Insert last dictation
action-check = Check
action-check-now = Check now
action-test = Test
action-stop = Stop
action-change = Change
action-type-shortcut = Type it
action-run = Run
action-back = Back
action-next = Next
action-skip = Skip
action-finish = Finish
action-erase = Delete all…
action-erase-now = Delete all

# Status
status-ready = Ready
status-recording = Recording
status-writing = Writing text
status-transcribing = Writing text
status-auto-language = Language is detected
status-ai-cleaning = Polishing text
status-transform = Running instruction

# Notices
notice-cancelled = Dictation was cancelled.
notice-recovered =
    { $n ->
        [one] { $num } unfinished recording was found
       *[other] { $num } unfinished recordings were found
    }
notice-recovered-rest = from the last session.
notice-no-tray = Govor is minimized. This system has no tray, so the window stays in the list to keep dictation working.
error-paste = The text was not pasted. It is saved in History.
error-model-missing = The model for { $lang } is missing. Dictation cannot start without it.
error-lid-missing = Language detection is not ready yet. Its model is not downloaded.
error-read-recording = The recording cannot be opened. { $error }
error-recognition = Recognition failed. The recording is saved in History. ({ $error })
error-download = The download for { $lang } failed. { $error }
error-command = The voice command failed. { $error }
error-command-needs-ai = Voice commands need local AI. Turn it on in Settings.
error-hotkeys = Shortcuts do not work. { $error }
error-microphone = The microphone cannot be started. { $error }
warning-limit = One more minute. Recording stops after 20 minutes.
warning-ai-fallback = AI failed. The plain text was pasted.
warning-preview-slow = Live preview was turned off. This computer cannot keep up with it.

# Floating bar
pill-processing = Writing text
pill-cancelled = Dictation cancelled
pill-time-left = { $time } left

# Shared labels
label-today = Today
label-yesterday = Yesterday
label-search = Search
label-nothing-found = No results.
label-language = Language
label-other-language = Another language
label-not-saved = Not saved yet
label-original-text = Original text
label-unknown-app = Other
label-dictation-language = Dictation language
label-last-dictation = Last dictation
label-earlier-today = Earlier today
label-preview-note = · a draft, the final text may differ
confirm-no-undo = This cannot be undone.
key-esc = Esc
date-short = { $month } { $day }
date-long = { $month } { $day }, { $year }
month-1 = January
month-2 = February
month-3 = March
month-4 = April
month-5 = May
month-6 = June
month-7 = July
month-8 = August
month-9 = September
month-10 = October
month-11 = November
month-12 = December
count-words =
    { $n ->
        [one] { $num } word
       *[other] { $num } words
    }

# Dictate
dictate-hold = Hold { $keys } and speak
dictate-release = When you let go, the text is pasted where your cursor is.
dictate-or-double-tap = or press the shortcut twice to dictate without holding keys
dictate-or-hands-free = or press { $keys } to dictate without holding keys
dictate-listening = Listening

# History
history-search-hint = Search text or application
history-suggest = Write { $write } whenever “{ $heard }” is heard?
history-audio-kept = The recording is saved, nothing was lost.
history-audio-gone = The recording no longer exists.
history-interrupted = Recording from an interrupted session
history-empty-title = Your dictations will appear here
history-empty-text = Hold { $keys } in any application and say a sentence.
badge-failed = Not recognized
badge-recovered = Recovered

# Notes
notes-first-title = Note
notes-new-title = New note
notes-untitled = Untitled
notes-hint = Type or dictate…
notes-saved = Saved
notes-not-saved = Not saved
notes-delete-title = Delete the note “{ $name }”?

# Dictionary
dict-intro = Names and words Govor must write exactly like this.
dict-write-as = Write as
dict-write-hint = Međimurje
dict-heard-as = When heard as
dict-heard-note = (separate variants with commas)
dict-heard-hint = medimurje, mejimurye
dict-col-write = Written as
dict-count =
    { $n ->
        [one] { $num } entry. The first 64 also help speech recognition itself.
       *[other] { $num } entries. The first 64 also help speech recognition itself.
    }
dict-empty-title = Teach Govor your words
dict-empty-text = Add a surname, place, or name that is often written wrong.
dict-file-kind = CSV file
dict-file-name = govor-dictionary.csv
dict-file-error = The file cannot be used: { $error }
dict-exported = The dictionary was saved to a file.
dict-imported =
    { $n ->
        [0] No new words. Everything in the file is already in the dictionary.
        [one] { $num } new word was added.
       *[other] { $num } new words were added.
    }

# Snippets
snippet-trigger = When you say
snippet-trigger-hint = my signature
snippet-body = Govor writes exactly this
snippet-note = AI never changes snippets. Line breaks stay.
snippet-empty-title = One word, a whole text
snippet-empty-text = Save a signature or address and insert it by voice.
snippet-delete-title = Delete the snippet “{ $name }”?

# Statistics
insights-saved = Dictation has saved you { $time } of typing.
insights-so-far = So far you have dictated { $words }.
insights-daily = Words per day, last 14 days
insights-apps = Where you dictate most
insights-note = Calculated only on this computer. Compared with typing 40 words per minute.
insights-empty-title = Your statistics will appear here
insights-empty-text = After your first dictation you will see how much typing you saved.
unit-words =
    { $n ->
        [one] word
       *[other] words
    }
unit-dictations =
    { $n ->
        [one] dictation
       *[other] dictations
    }
unit-wpm =
    { $n ->
        [one] word per minute
       *[other] words per minute
    }
unit-streak =
    { $n ->
        [one] day in a row
       *[other] days in a row
    }

# Settings
settings-general = General
settings-sound = Microphone and sound
settings-microphone = Microphone
settings-shortcuts = Shortcuts
settings-languages = Languages
settings-cleanup = Text cleanup
settings-styles = Styles
settings-ai = Local AI
settings-privacy = Privacy
settings-live-preview = Live preview

general-look = Appearance
general-ui-language = Interface language
general-theme = Theme
general-theme-note = Follow the system theme or pick one.
theme-system = System
theme-light = Light
theme-dark = Dark
general-idle-bar = Thin bar when idle
general-idle-bar-note = A small mark at the bottom of the screen while you are not dictating.
general-startup = Startup and updates
general-autostart = Start with the system
general-autostart-note = Govor opens hidden and waits for the shortcut.
general-updates = Check for updates
general-version = Version { $version } is installed.
general-memory = Memory
general-unload = Release speech models
general-unload-note = While Govor is idle, memory is returned to the computer.
general-unload-after = after { $n } min
general-unload-never = never
update-disabled = Update checks are turned off.
update-checking = Checking…
update-available = Version { $version } is available.
update-none = You have the latest version.
update-failed = The check failed. Check your internet connection and try again.

mic-note = The list refreshes when you open it.
mic-default = System default microphone
mic-missing = The selected microphone is not connected
mic-test = Microphone test
mic-test-idle = Check that Govor can hear you.
mic-test-note = Say something. The bars should move.
mic-heard = I can hear you well
sound-title = Sound
sound-chime = Sound at start and end
sound-chime-note = A short signal when recording starts and stops.

shortcut-hold = Dictate while held
shortcut-hold-note = Let go to finish.
shortcut-double = Double press to dictate without holding
shortcut-double-note = The same shortcut, pressed twice.
shortcut-hands-free = Dictate without holding keys
shortcut-hands-free-note = Once to start, once to finish.
shortcut-command = Voice command
shortcut-command-note = Changes the selected text the way you say.
shortcut-paste = Paste last dictation
shortcut-language = Switch language
shortcut-press = Press a new shortcut…
shortcut-type-hint = Ctrl+Alt+K
shortcut-taken = is already used by “{ $name }”. Choose another shortcut.
shortcut-unsupported = cannot be a shortcut. Combine Ctrl or Alt with a letter, Space, or F1 to F12.
shortcut-mouse-note = An extra mouse button works too. On Wayland only keyboard shortcuts work. Type the Super or Win key by hand.

languages-yours = Your languages
languages-detect = Detect language automatically
languages-detect-note = Govor chooses between the languages you turned on.
languages-add = Add a language
languages-search = Search languages
languages-refresh = Refresh language list
languages-same-model = Same model as { $lang }
languages-no-list = The language list is not downloaded yet. Connect to the internet and refresh it.
language-downloading = Downloading, { $n }%
language-missing = The model is not downloaded yet.
language-update = A newer model is available.
language-active = You are dictating in this language.
language-use-now = Dictate in this language
language-remove = Remove from list
variant-standard = Standard
variant-latn = Latin
variant-cyrl = Cyrillic
variant-deva = Devanagari
variant-arab = Arabic script
variant-latin-russian = Latin, Russian
variant-br = Brazil
variant-pt = Portugal
variant-eg = Egypt
variant-gb = UK
variant-us = US

cleanup-amount = How much to polish
cleanup-none = None
cleanup-none-note = Exactly what was recognized.
cleanup-light = Light
cleanup-light-note = Removes sounds like “um” and tidies spacing.
cleanup-medium = Medium
cleanup-medium-note = Also fixes grammar and corrections you make while speaking.
cleanup-high = High
cleanup-high-note = Also shortens sentences slightly without changing the meaning.
badge-needs-ai = needs local AI
cleanup-ai-off = Local AI is off, so text only gets light cleanup.
cleanup-live = While you speak
cleanup-preview-note = Draft text appears during dictation.
cleanup-low-cpu = Save processor
cleanup-low-cpu-note = The preview refreshes less often.
cleanup-enter = “Press enter” command
cleanup-enter-note = When you say it at the end, Govor presses Enter.

styles-intro = How AI polishes text depending on where you write.
styles-apps = Applications
styles-ai-off = Styles work only when local AI is on.
styles-gnome-note = GNOME on Wayland does not reveal the active application, so the default style is used there.
style-plain = Neutral
style-formal = Formal
style-casual = Casual
style-very-casual = Very casual
group-code = Code editors
group-code-apps = VS Code, JetBrains, Zed
group-terminal = Terminals
group-terminal-apps = Konsole, kitty, PowerShell
group-ai = AI chats
group-ai-apps = ChatGPT, Claude, Ollama
group-email = Email
group-email-apps = Thunderbird, Outlook
group-work = Work chat
group-work-apps = Slack, Teams, Zulip
group-personal = Personal messages
group-personal-apps = WhatsApp, Signal, Discord

ai-enable = Polish text with local AI
ai-enable-note = Text stays on this computer. If AI fails, the plain text is pasted.
ai-model = Model
ai-pick-model = Choose a model
ai-server = The server
ai-not-checked = The connection has not been checked yet.
ai-checking = Checking the connection…
ai-connected = { $server } is running, { $models }
ai-offline = { $server } is not responding. Start it and check again.
ai-models =
    { $n ->
        [one] { $num } model
       *[other] { $num } models
    }
ai-advanced = Advanced
ai-advanced-note = Address { $url } · remote server { $remote }
ai-remote-on = allowed
ai-remote-off = off
ai-address = Server address
ai-address-note = Ollama, LM Studio, or another local server.
ai-remote = Allow a remote server
ai-remote-note = Dictated text then leaves over the network.
ai-remote-warning = The address is not on this computer. Dictated text is sent over the network.
ai-remote-blocked = The address is not on this computer, so Govor will not use it until you allow it under Advanced.
transforms-title = Transforms
transforms-note = Select text in any application, then run an instruction.
transform-name = Name
transform-instruction = Instruction
transform-hint = Shorten to three sentences and keep what matters most.
transform-polish = Polish
transform-polish-note = Improve clarity and spelling, keep the meaning and language.
transform-prompt = Turn into an AI prompt
transform-prompt-note = Rewrite the text into a clear prompt for an AI assistant.

privacy-note = Audio and text stay on this computer. No account, no tracking.
privacy-history = Keep history
privacy-history-note = Older dictations are deleted automatically.
retention-never = do not keep
retention-day = 24 hours
retention-month = 30 days
retention-forever = forever
privacy-audio = Keep audio recordings
privacy-audio-note = Otherwise a recording is deleted as soon as dictation succeeds.
privacy-erase-title = Deletion
privacy-erase = Delete all data
privacy-erase-note = History, dictionary, snippets, notes, recordings, and settings. This cannot be undone.
privacy-erase-confirm = Delete all data?

# First run
first-mic-title = Can we hear you?
first-mic-text = Choose a microphone and say something.
first-lang-title = Which languages do you speak?
first-lang-text = Models are downloaded once and work offline.
first-lang-more = You can add other languages later in Settings.
first-try-title = Say your first sentence
first-try-hint = Your text will appear here.
first-try-done = It works. You are ready.
