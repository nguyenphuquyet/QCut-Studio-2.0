#!/bin/bash
# Build the macOS deliverables from the staged portable folder:
#   dist/QCut-Studio-<version>-macos-<arch>.zip           (QCut Studio.app, portable)
#   dist/QCut-Studio-<version>-macos-<arch>.dmg           (drag-to-Applications disk image)
#   dist/QCut-Studio-<version>-macos-<arch>.pkg           (installer, installs into /Applications)
#   dist/QCut-Studio-<version>-macos-<arch>-uninstall.pkg (removes the app)
#
# Usage: bash installer/macos/package.sh <version> <arch>
# Expects dist/QCut-Studio-<version>-macos-<arch>/ staged by the workflow.
set -euo pipefail

VERSION="${1:?usage: package.sh VERSION ARCH}"
ARCH="${2:?usage: package.sh ARCH}"
NAME="QCut-Studio-${VERSION}-macos-${ARCH}"
STAGE="dist/${NAME}"
APP_NAME="QCut Studio.app"
BUNDLE_ID="com.qcutstudio.app"
WORK=".tmp/macos-package"

DMG_DIR="${WORK}/dmg"
APP="${DMG_DIR}/${APP_NAME}"
ICONSET="${WORK}/AppIcon.iconset"
PKG_ROOT="${WORK}/pkg-root"

ZIP="dist/${NAME}.zip"
DMG="dist/${NAME}.dmg"
PKG="dist/${NAME}.pkg"
UNINSTALL_PKG="dist/${NAME}-uninstall.pkg"

for need in \
  "${STAGE}/qcut-studio" \
  "${STAGE}/libonnxruntime.dylib" \
  "${STAGE}/assets/fonts/BeVietnamPro-Regular.ttf" \
  "${STAGE}/tools/piper/piper" \
  "${STAGE}/tools/piper/piper_cli.py" \
  "${STAGE}/tools/python/bin/python3" \
  "${STAGE}/tools/models/piper/CapcutNuHoatNgon.onnx" \
  "public/logo.png"; do
  if [ ! -e "${need}" ]; then
    echo "Thiếu ${need} để đóng gói macOS" >&2
    exit 1
  fi
done

rm -rf "${WORK}"
mkdir -p "${APP}/Contents/MacOS" "${APP}/Contents/Resources"

# Executable + ONNX Runtime dynamic library live in Contents/MacOS (the app
# loads libonnxruntime.dylib from its own executable folder).
cp "${STAGE}/qcut-studio" "${APP}/Contents/MacOS/qcut-studio"
chmod +x "${APP}/Contents/MacOS/qcut-studio"
cp "${STAGE}/libonnxruntime.dylib" "${APP}/Contents/MacOS/libonnxruntime.dylib"
if [ -f "${STAGE}/libonnxruntime_providers_shared.dylib" ]; then
  cp "${STAGE}/libonnxruntime_providers_shared.dylib" "${APP}/Contents/MacOS/"
fi

# Resources live in Contents/Resources (base_root() resolves this folder when
# running from inside a .app bundle).
for item in assets public tools licenses README.md LICENSE; do
  if [ -e "${STAGE}/${item}" ]; then
    cp -R "${STAGE}/${item}" "${APP}/Contents/Resources/"
  fi
done

cat > "${APP}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>vi</string>
  <key>CFBundleDisplayName</key>
  <string>QCut Studio</string>
  <key>CFBundleExecutable</key>
  <string>qcut-studio</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>${BUNDLE_ID}</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>QCut Studio</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.video</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSHumanReadableCopyright</key>
  <string>© 2026 QCut Studio</string>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
EOF
printf 'APPL????' > "${APP}/Contents/PkgInfo"

# App icon (.icns) generated from the shared PNG logo. The source artwork is
# square/full-bleed, so compose it into the standard macOS icon grid (rounded
# square with transparent margins); otherwise the Dock icon looks oversized
# next to native apps.
ICON_SOURCE="${WORK}/icon-source-1024.png"
if [ -f "public/icon-macos-1024.png" ]; then
  # Pre-rendered standard macOS icon grid (788x788 rounded artwork inside a
  # 1024x1024 transparent canvas) so the Dock icon never looks oversized.
  cp "public/icon-macos-1024.png" "${ICON_SOURCE}"
elif command -v swift >/dev/null 2>&1; then
  if ! swift installer/macos/make_icon.swift "public/logo.png" "${ICON_SOURCE}"; then
    echo "Cảnh báo: không tạo được icon macOS cách điệu, dùng logo gốc" >&2
    cp "public/logo.png" "${ICON_SOURCE}"
  fi
else
  echo "Cảnh báo: không có swift, dùng logo gốc cho icon macOS" >&2
  cp "public/logo.png" "${ICON_SOURCE}"
fi
mkdir -p "${ICONSET}"
for sz in 16 32 128 256 512; do
  sips -z "${sz}" "${sz}" "${ICON_SOURCE}" --out "${ICONSET}/icon_${sz}x${sz}.png" >/dev/null
  dbl=$((sz * 2))
  sips -z "${dbl}" "${dbl}" "${ICON_SOURCE}" --out "${ICONSET}/icon_${sz}x${sz}@2x.png" >/dev/null
done
iconutil -c icns "${ICONSET}" -o "${APP}/Contents/Resources/AppIcon.icns"

# Ad-hoc code signature: required on Apple Silicon and avoids "invalid
# signature" warnings after the bundle is assembled/modified.
xattr -cr "${APP}" >/dev/null 2>&1 || true
if ! codesign --force --deep --sign - "${APP}"; then
  echo "Cảnh báo: ký sâu thất bại, ký lại bundle chính" >&2
  codesign --force --sign - "${APP}"
fi
codesign --verify --deep --strict "${APP}" || echo "Cảnh báo: xác minh chữ ký ad-hoc thất bại"

# ---------- Headless functional self-test on the assembled .app ----------
SELFTEST_REPORT="${WORK}/selftest-app.json"
if ! STUDIO_DATA_DIR="${WORK}/selftest-data" PYTHONDONTWRITEBYTECODE=1 "${APP}/Contents/MacOS/qcut-studio" --self-test "${SELFTEST_REPORT}"; then
  echo "Self-test trên QCut Studio.app thất bại" >&2
  cat "${SELFTEST_REPORT}" 2>/dev/null || true
  exit 1
fi
cat "${SELFTEST_REPORT}"

# ---------- Portable zip (contains QCut Studio.app) ----------
rm -f "${ZIP}"
ditto -c -k --keepParent "${APP}" "${ZIP}"
test -s "${ZIP}"

# ---------- DMG (drag QCut Studio.app into Applications) ----------
ln -sfn /Applications "${DMG_DIR}/Applications"
rm -f "${DMG}"
hdiutil create -volname "QCut Studio" -srcfolder "${DMG_DIR}" -ov -format UDZO "${DMG}" >/dev/null
test -s "${DMG}"

# ---------- Installer .pkg (installs into /Applications) ----------
rm -rf "${PKG_ROOT}"
mkdir -p "${PKG_ROOT}"
ditto "${APP}" "${PKG_ROOT}/${APP_NAME}"
rm -f "${PKG}"
pkgbuild \
  --root "${PKG_ROOT}" \
  --identifier "${BUNDLE_ID}" \
  --version "${VERSION}" \
  --install-location /Applications \
  --scripts installer/macos/pkg-scripts \
  --ownership recommended \
  "${PKG}"
test -s "${PKG}"

# ---------- Uninstaller .pkg (script-only, removes the app) ----------
rm -f "${UNINSTALL_PKG}"
pkgbuild \
  --nopayload \
  --identifier "${BUNDLE_ID}.uninstall" \
  --version "${VERSION}" \
  --scripts installer/macos/uninstall-scripts \
  "${UNINSTALL_PKG}"
test -s "${UNINSTALL_PKG}"

# Clean up staging so only the deliverables remain under dist/.
rm -rf "${STAGE}"

ls -lh "${ZIP}" "${DMG}" "${PKG}" "${UNINSTALL_PKG}"
