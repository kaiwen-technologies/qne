; Qne's additions to Tauri's installer (ADR-0017).

; The page of the uninstaller deletes all data after a single tick. Ask once more, and keep the
; data unless the answer is yes. Without a window, /DELETEAPPDATA on the command line is the answer.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $PassiveMode <> 1
  ${AndIfNot} ${Silent}
    ${If} $LANGUAGE = ${LANG_TURKISH}
      StrCpy $0 "Bu bilgisayardaki bütün Qne verileri silinecek: şifreli profiliniz, modüller ve sakladıkları. Bu geri alınamaz. Yalnız kendi aldığınız bir yedek onları geri getirebilir.$\n$\nVeriler de silinsin mi? Hayır derseniz yalnız program kaldırılır."
    ${Else}
      StrCpy $0 "All data of Qne on this computer will be deleted: your encrypted profile, the modules and what they stored. This cannot be undone. Only a backup that you made yourself can bring it back.$\n$\nDelete the data too? If you choose No, only the program is removed."
    ${EndIf}
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "$0" IDYES +2
    StrCpy $DeleteAppDataCheckboxState 0
  ${EndIf}
!macroend
