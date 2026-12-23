Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!ifndef VERSION
  !define VERSION "1.0.7"
!endif
!ifndef VERSION4
  !define VERSION4 "1.0.7.0"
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
!ifndef OUT_FILE
  !define OUT_FILE "dist\QCut-Studio-win-x64-setup.exe"
!endif

Name "QCut Studio ${VERSION}"
Caption "Bộ cài đặt QCut Studio ${VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\QCut Studio"
InstallDirRegKey HKCU "Software\QCut Studio" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
SetCompressorDictSize 64
BrandingText "QCut Studio ${VERSION}"
Icon "${ICON_FILE}"
UninstallIcon "${ICON_FILE}"
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VERSION4}"
VIAddVersionKey /LANG=1066 "ProductName" "QCut Studio"
VIAddVersionKey /LANG=1066 "FileDescription" "Bộ cài đặt QCut Studio"
VIAddVersionKey /LANG=1066 "CompanyName" "QCut Studio"
VIAddVersionKey /LANG=1066 "FileVersion" "${VERSION4}"
VIAddVersionKey /LANG=1066 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1066 "LegalCopyright" "QCut Studio"
VIAddVersionKey /LANG=1066 "Comments" "Trình chỉnh sửa video, phụ đề, dịch và lồng tiếng"

!define MUI_ABORTWARNING
!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"

; Toàn bộ giao diện bộ cài đặt bằng tiếng Việt
!define MUI_WELCOMEPAGE_TITLE "Chào mừng đến với QCut Studio ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Bộ cài đặt sẽ cài đặt QCut Studio ${VERSION} — trình chỉnh sửa video, phụ đề, dịch và lồng tiếng — vào máy tính của bạn.$\r$\n$\r$\nNhấn Tiếp tục để bắt đầu."
!define MUI_LICENSEPAGE_TEXT_TOP "Vui lòng đọc và chấp nhận giấy phép để tiếp tục cài đặt QCut Studio."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Chọn thư mục cài đặt QCut Studio. Nhấn Cài đặt để bắt đầu."
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "Cài đặt hoàn tất"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "QCut Studio ${VERSION} đã được cài đặt."
!define MUI_FINISHPAGE_TITLE "Đã cài đặt QCut Studio ${VERSION}"
!define MUI_FINISHPAGE_TEXT "QCut Studio ${VERSION} đã được cài đặt thành công.$\r$\n$\r$\nNhấn Hoàn tất để đóng bộ cài đặt."
!define MUI_FINISHPAGE_RUN "$INSTDIR\qcut-studio.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Chạy QCut Studio ngay"
!define MUI_FINISHPAGE_NOREBOOTSUPPORT

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${LICENSE_FILE}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!define MUI_UNWELCOMEPAGE_TITLE "Gỡ cài đặt QCut Studio ${VERSION}"
!define MUI_UNWELCOMEPAGE_TEXT "Trình gỡ cài đặt sẽ xóa QCut Studio ${VERSION} khỏi máy tính.$\r$\n$\r$\nDữ liệu người dùng và các dự án đã chỉnh sửa sẽ được giữ nguyên. Nhấn Tiếp tục để bắt đầu."
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Xác nhận gỡ cài đặt QCut Studio khỏi máy tính."
!define MUI_UNFINISHPAGE_NOAUTOCLOSE

!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "Vietnamese"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "QCut Studio yêu cầu Windows 64-bit (x64)."
    Abort
  ${EndIf}
FunctionEnd

Section "QCut Studio (bắt buộc)" SEC_MAIN
  SectionIn RO
  SetShellVarContext current
  SetRegView 64
  SetOutPath "$INSTDIR"
  File /r "${STAGE_DIR}\*"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\QCut Studio"
  CreateShortcut "$SMPROGRAMS\QCut Studio\QCut Studio.lnk" "$INSTDIR\qcut-studio.exe" "" "$INSTDIR\qcut-studio.exe" 0
  CreateShortcut "$SMPROGRAMS\QCut Studio\Gỡ cài đặt QCut Studio.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\QCut Studio.lnk" "$INSTDIR\qcut-studio.exe" "" "$INSTDIR\qcut-studio.exe" 0

  WriteRegStr HKCU "Software\QCut Studio" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "DisplayName" "QCut Studio ${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "Publisher" "QCut Studio"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "DisplayIcon" "$INSTDIR\qcut-studio.exe,0"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  SetRegView 64
  Delete "$DESKTOP\QCut Studio.lnk"
  Delete "$SMPROGRAMS\QCut Studio\QCut Studio.lnk"
  Delete "$SMPROGRAMS\QCut Studio\Gỡ cài đặt QCut Studio.lnk"
  RMDir "$SMPROGRAMS\QCut Studio"

  ; Xóa các tệp chương trình nhưng giữ lại thư mục dữ liệu người dùng (data\).
  Delete "$INSTDIR\*.*"
  RMDir /r "$INSTDIR\assets"
  RMDir /r "$INSTDIR\public"
  RMDir /r "$INSTDIR\tools"
  RMDir /r "$INSTDIR\licenses"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\QCut Studio"
  DeleteRegKey HKCU "Software\QCut Studio"
SectionEnd
