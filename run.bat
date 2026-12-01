@echo off
chcp 65001 >nul
cd /d "%~dp0"
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where cargo >nul 2>nul || (
  echo Chua co Rust. Xem huong dan trong build.bat hoac README.md ^(tai rustup-init.exe tai https://rustup.rs^).
  pause
  exit /b 1
)
taskkill /F /T /IM SngTrans.exe >nul 2>nul
cargo build --release || goto :err
echo.
echo === Dang chay SngTrans (cua so nay hien nhat ky, dong lai de thoat) ===
start "" /wait "target\release\SngTrans.exe" --debug
echo.
echo Chuong trinh da dung. Neu co loi, xem phia tren hoac file %%APPDATA%%\SngTrans\sngtrans.log
pause
exit /b 0
:err
echo Co loi khi bien dich. Copy dong chu do o tren gui lai de duoc sua.
pause
