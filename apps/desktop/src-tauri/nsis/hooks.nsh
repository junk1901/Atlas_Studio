; 이름을 바꾸기 전의 앱(Asset Studio)을 치운다. 이름이 다르면 Windows는 다른 앱으로 여겨 둘 다 남긴다.
; 앱 데이터는 두 이름이 함께 쓰므로 지우지 않는다. 설정과 라이브러리는 새 앱이 이어서 쓴다.
!define OLDNAME "Asset Studio"
!define OLDKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDNAME}"
Var OldUninstaller
Var OldFolder

!macro NSIS_HOOK_PREINSTALL
  ReadRegStr $OldUninstaller HKCU "${OLDKEY}" "UninstallString"
  ReadRegStr $OldFolder HKCU "${OLDKEY}" "Publisher"
  ${If} $OldUninstaller != ""
  ${AndIf} $OldFolder == "${OLDNAME}"
    StrCpy $OldUninstaller $OldUninstaller -1 1 ; 앞뒤 따옴표
    ${GetParent} $OldUninstaller $OldFolder
    !insertmacro CheckIfAppIsRunning "$OldFolder\${MAINBINARYNAME}.exe" "${OLDNAME}"
    ; `_?=`를 주어야 끝날 때까지 기다린다. 그러면 스스로는 지우지 못하므로 남은 것을 여기서 지운다.
    ClearErrors
    ExecWait '"$OldUninstaller" /S _?=$OldFolder' $0
    ${IfNot} ${Errors}
    ${AndIf} $0 = 0
      Delete "$OldUninstaller"
      RMDir "$OldFolder"
      DeleteRegKey HKCU "Software\${OLDNAME}"
    ${EndIf}
  ${EndIf}
!macroend
