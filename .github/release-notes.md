## Dose DAP: leggere prima di usare i dati

- Il tag DICOM `(0018,115E)` viene letto in **dGy·cm²**, come previsto dallo
  standard, e non più indovinato dalla grandezza del numero.
- Se l'apparecchio scrive già in **Gy·m²**, sceglierlo (scheda «Anni e filtri»,
  oppure `--dap-unit gym2`), altrimenti i valori risultano 100 000 volte troppo
  bassi. I valori implausibili sono evidenziati in giallo.
- La dose di ingresso (Entrance Dose) non è più riportata nella colonna DAP.
- Per ogni studio sono riportati tutti i valori DAP, uno per colonna, non la
  somma.
- **Rifare le esportazioni fatte con v0.1.0-rc.1**: i valori possono differire.
  Se l'apparecchio segue lo standard, le dosi grezze sotto 0,1 dGy·cm²
  risultavano 100 000 volte troppo alte.
- Controllare sempre i valori sulla console dell'apparecchio.

## DAP dose: read this before using the data

- DICOM tag `(0018,115E)` is read as **dGy·cm²**, as the standard defines it,
  instead of being guessed from the size of the number.
- If your device already writes **Gy·m²**, select it (Years & Filters card, or
  `--dap-unit gym2`), or every value will be 100,000 times too low. Implausible
  values are highlighted in yellow.
- An entrance dose is no longer put in the DAP column.
- Each study shows all its DAP values, one per column, not their sum.
- **Redo exports made with v0.1.0-rc.1**: values can differ. If your device
  follows the standard, raw doses under 0.1 dGy·cm² came out 100,000 times too
  high.
- Check the values against the device console.

## Novità di questa versione

- **Ogni valore DAP ha la sua colonna**, nell'ordine di acquisizione. Prima ne
  compariva uno solo per studio.
- **Letti i report di dose** (DICOM SR): compaiono anche i valori che nessuna
  immagine salvata contiene e gli esami che hanno solo il report. I totali per
  esame non sono riportati.
- Si può limitare il numero di valori per esame (campo «Valori DAP per esame»,
  oppure `--dap-values N`); in tal caso il foglio *Note* lo dichiara.
- Il programma avvisa se un report contiene un valore che non sa leggere, o se
  i report indicano che l'unità DAP scelta è sbagliata.
- La lettura dei report è stata provata con file di prova, non con quelli del
  vostro apparecchio: controllare qualche esame sulla console.

## New in this version

- **Every DAP value has its own column**, in the order acquired. Before, each
  study showed only one.
- **Dose reports are read** (DICOM SR): values that no saved image holds are
  listed too, and so are exams that have only a report. Exam totals are not.
- The number of values per exam can be limited (the *DAP values per exam*
  field, or `--dap-values N`); the *Notes* sheet then says so.
- The program says when a report holds a value it cannot read, or when the
  reports show that the chosen DAP unit is wrong.
- Report reading has been tested with generated files, not with your device's:
  check a few exams on the console.

## Download

| File | Platform |
|---|---|
| `dicom_to_excel-@TAG@-x86_64-pc-windows-msvc.exe` | Windows 10/11, 64-bit |
| `dicom_to_excel-@TAG@-x86_64.AppImage` | Linux x86_64, glibc 2.28 or newer |
| `dicom_to_excel-@TAG@-aarch64-apple-darwin.zip` | macOS 11 or newer, Apple silicon |
| `dicom_to_excel-@TAG@-x86_64-apple-darwin.zip` | macOS 11 or newer, Intel (a Rust Tier 2 target) |

**None of the downloads is code-signed or notarized.** Check the SHA-256 sum
below before the first run.

- **Windows:** SmartScreen may block it: *More info → Run anyway*.
- **macOS:** unzip, open once (macOS refuses), then *System Settings → Privacy
  & Security → Open Anyway*.
- **Linux:** `chmod +x`, then run. Without FUSE add `--appimage-extract-and-run`.

## AVVERTENZA

**Non approvato medicalmente.** Non è un programma medico certificato e non
deve essere utilizzato per diagnosi, trattamenti o decisioni mediche. Fornito
"così com'è", senza garanzie; Bigm non si assume alcuna responsabilità. Chi
ripubblica o sviluppa a partire da questo programma deve attribuire il giusto
credito a Bigm. Testo completo nel README.

*Disclaimer: not medically approved; do not use it for diagnosis, treatment or
any medical decision. Provided "as is", without warranty. Credit to Bigm is
required when republishing. Full text in the README.*
