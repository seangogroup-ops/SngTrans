@echo off
chcp 65001 >nul
cd /d "%~dp0"
if not exist Cargo.toml goto :nosrc
rem rustup cai cargo vao thu muc nay; bam dup file .bat thi PATH moi chua duoc nap nen them thang vao day
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where cargo >nul 2>nul || goto :norust

rem tat ban dang chay de khong bi khoa file .exe
taskkill /F /T /IM SngTrans.exe >nul 2>nul

echo === Phien ban Rust ^(can 1.80 tro len^) ===
rustc --version
echo.
echo === Dang bien dich SngTrans ^(lan dau hoi lau vi phai tai thu vien^) ===
cargo build --release
if errorlevel 1 goto :err
if not exist target\release\SngTrans.exe goto :nofile
if not exist dist mkdir dist
copy /y target\release\SngTrans.exe dist\SngTrans.exe >nul
if not exist dist\SngTrans.exe goto :nofile

echo.
echo XONG!  dist\SngTrans.exe  ^(mot file duy nhat, chay duoc tren moi may Windows 10/11^)
echo.
echo Dang mo SngTrans...
start "" "dist\SngTrans.exe"
echo SngTrans chay o khay he thong, khong co cua so chinh.
echo Neu khong thay bieu tuong thi bam mui ten hien them bieu tuong canh dong ho.
echo.
pause
exit /b 0

:nosrc
echo KHONG THAY Cargo.toml trong thu muc nay:
echo   %CD%
echo.
echo Co the ban dang bam dup build.bat ngay trong file .zip.
echo Hay chuot phai file .zip, chon Extract All, mo thu muc vua giai nen roi bam dup build.bat.
echo.
pause
exit /b 1

:norust
echo Chua co Rust. Cai theo 2 buoc:
echo   1. Tai va chay rustup-init.exe tai https://rustup.rs  ^(chon muc 1: mac dinh^)
echo   2. Neu rustup bao thieu Visual Studio Build Tools: cai "Desktop development with C++", xong chay lai rustup-init.exe
echo Cai xong bam dup lai file nay.
echo.
pause
exit /b 1

:nofile
echo.
echo Build xong nhung khong thay file SngTrans.exe.
echo Rat co the phan mem diet virus ^(Windows Security^) da chan hoac xoa file nay.
echo Mo Windows Security, vao Virus and threat protection, Protection history de khoi phuc file,
echo hoac them thu muc nay vao Exclusions roi chay lai.
echo.
pause
exit /b 1

:err
echo.
echo Co loi khi bien dich. Copy toan bo dong chu o tren gui lai de duoc sua.
pause
exit /b 1
