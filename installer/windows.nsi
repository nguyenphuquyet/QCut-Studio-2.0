; QCut Studio - Vietnamese NSIS installer (Unicode)
; Builds a per-user installer that places qcut-studio.exe together with the
; bundled libraries/resources (assets\ and public\) in the same directory.
;
; Usage (from the repository root, or pass absolute paths):
;   makensis /DVERSION=2.3.1 /DVERSION4=2.3.1.0 ^
;     /DSTAGE_DIR="%CD%\dist\QCut-Studio" ^
;     /DICON_FILE="%CD%\public\logo.ico" ^
;     /DOUTFILE="%CD%\dist\QCut-Studio-2.3.1-win-x64-setup.exe" ^
;     installer\windows.nsi

Unicode true
ManifestDPIAware true

!include "MUI2.nsh"
!include "LogicLib.nsh"

; ---------------------------------------------------------------------------
; Build parameters (override with /DNAME=value on the makensis command line)
; ---------------------------------------------------------------------------
!ifndef VERSION
  !define VERSION "2.3.1"
!endif
!ifndef VERSION4
  !define VERSION4 "2.3.1.0"
!endif
!ifndef STAGE_DIR
  !define STAGE_DIR "dist\QCut-Studio"
!endif
!ifndef ICON_FILE
  !define ICON_FILE "public\logo.ico"
!endif
!ifndef LICENSE_FILE
  !define LICENSE_FILE "LICENSE"
!endif
!ifndef OUTFILE
  !define OUTFILE "dist\QCut-Studio-${VERSION}-win-x64-setup.exe"
!endif
!ifndef APP_EXE
  !define APP_EXE "qcut-studio.exe"
!endif

!define APP_NAME "QCut Studio"
!define APP_PUBLISHER "QCut Studio"
!define APP_URL "https://github.com/nguyenphuquyet/QCut-Studio-2.0"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio"
!define APP_KEY "Software\QCut Studio"

Name "${APP_NAME} ${VERSION}"
Caption "${APP_NAME} ${VERSION} - Trình cài đặt"
BrandingText "${APP_NAME} ${VERSION}"
OutFile "${OUTFILE}"

; Per-user install: no UAC prompt, and the app can write its data folder
; (default: <InstallDir>\data) next to the executable.
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\QCut Studio"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"

ShowInstDetails show
ShowUninstDetails show

; ---------------------------------------------------------------------------
; Version information shown in file properties
; ---------------------------------------------------------------------------
VIProductVersion "${VERSION4}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "FileDescription" "Trình cài đặt ${APP_NAME}"
VIAddVersionKey "FileVersion" "${VERSION4}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "© 2026 ${APP_PUBLISHER}"

; ---------------------------------------------------------------------------
; Modern UI 2 - Vietnamese
; ---------------------------------------------------------------------------
!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC

!define MUI_WELCOMEPAGE_TITLE "Chào mừng đến với ${APP_NAME} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Trình cài đặt sẽ cài đặt ${APP_NAME} ${VERSION} vào máy tính của bạn.$\r$\n$\r$\nỨng dụng được cài theo từng người dùng (không cần quyền quản trị). Toàn bộ thư viện và tài nguyên (assets\, public\) được đặt cùng thư mục với tệp thực thi ${APP_EXE}.$\r$\n$\r$\nNhấn Tiếp tục để bắt đầu."

!define MUI_LICENSEPAGE_CHECKBOX
!define MUI_LICENSEPAGE_CHECKBOX_TEXT "Tôi đồng ý với các điều khoản trong giấy phép"

!define MUI_DIRECTORYPAGE_TEXT_TOP "Chọn thư mục cài đặt ${APP_NAME}. Thư mục này sẽ chứa ${APP_EXE}, thư mục assets\ (font), thư mục public\ (logo, nhạc mẫu) và thư mục data\ khi chạy."

!define MUI_FINISHPAGE_TITLE "${APP_NAME} đã được cài đặt xong"
!define MUI_FINISHPAGE_TEXT "${APP_NAME} ${VERSION} đã được cài đặt thành công.$\r$\n$\r$\nThư viện và tài nguyên nằm cùng thư mục với ${APP_EXE}. Bạn có thể chạy ứng dụng ngay bây giờ hoặc mở lại từ lối tắt."
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Chạy ${APP_NAME} ngay"
!define MUI_FINISHPAGE_LINK "Dự án trên GitHub: nguyenphuquyet/QCut-Studio-2.0"
!define MUI_FINISHPAGE_LINK_LOCATION "${APP_URL}"
!define MUI_FINISHPAGE_NOREBOOTSUPPORT

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${LICENSE_FILE}"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Vietnamese"

; ---------------------------------------------------------------------------
; Installer sections
; ---------------------------------------------------------------------------
Section "${APP_NAME} (bắt buộc)" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  SetOverwrite on

  ; EXE + libraries/resources side by side: assets\fonts and public\music/logo
  File /r "${STAGE_DIR}\*.*"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Application + uninstall registry entries
  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${APP_KEY}" "Version" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME} ${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "${APP_URL}"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1

  ; Start Menu folder (always created; the optional shortcut section adds the app link)
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\Gỡ cài đặt ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\Uninstall.exe" 0
SectionEnd

Section "Lối tắt Desktop" SecDesktop
  SetOutPath "$INSTDIR"
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

Section "Lối tắt Start Menu" SecStartMenu
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  SetOutPath "$INSTDIR"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Ứng dụng ${APP_NAME}, thư viện font (assets\), logo và nhạc mẫu (public\) được đặt cùng cấp với ${APP_EXE}."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Tạo lối tắt ${APP_NAME} trên màn hình Desktop."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecStartMenu} "Tạo lối tắt ${APP_NAME} trong menu Start."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; ---------------------------------------------------------------------------
; Uninstaller
; ---------------------------------------------------------------------------
Section "Uninstall"
  ; Keep the user's data\ folder (projects, database, downloaded models).
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  RMDir /r "$INSTDIR\assets"
  RMDir /r "$INSTDIR\public"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Gỡ cài đặt ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd
