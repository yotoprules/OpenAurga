; The installer's own texts. Windows' language decides which one it uses, and English comes first because it is the one for all others.

!macro Language NAME LICENCE RUNNING BITS SHORTCUT SETTINGS
  !insertmacro MUI_LANGUAGE "${NAME}"
  LangString LICENCE ${LANG_${NAME}} "${LICENCE}"
  LangString RUNNING ${LANG_${NAME}} "${RUNNING}"
  LangString BITS ${LANG_${NAME}} "${BITS}"
  LangString SHORTCUT ${LANG_${NAME}} "${SHORTCUT}"
  LangString SETTINGS ${LANG_${NAME}} "${SETTINGS}"
!macroend

!insertmacro Language "English" \
  "You don't have to accept this licence to use the program. It covers sharing and changing it." \
  "OpenAurga is running. Close it, then choose Retry." \
  "OpenAurga needs a 64-bit version of Windows." \
  "Desktop shortcut" \
  "Also delete your settings, saved devices and passcodes?"

!insertmacro Language "German" \
  "Sie müssen diese Lizenz nicht annehmen, um das Programm zu benutzen. Sie regelt das Weitergeben und Ändern." \
  "OpenAurga läuft noch. Schließen Sie es, und wählen Sie dann „Wiederholen“." \
  "OpenAurga braucht eine 64-Bit-Version von Windows." \
  "Verknüpfung auf dem Desktop" \
  "Auch Ihre Einstellungen, gespeicherten Geräte und Passcodes löschen?"

!insertmacro Language "Spanish" \
  "No hace falta aceptar esta licencia para usar el programa. Regula cómo compartirlo y modificarlo." \
  "OpenAurga está en ejecución. Ciérrelo y elija Reintentar." \
  "OpenAurga necesita una versión de Windows de 64 bits." \
  "Acceso directo en el escritorio" \
  "¿Eliminar también los ajustes, los dispositivos guardados y los códigos de acceso?"

!insertmacro Language "French" \
  "Il n'est pas nécessaire d'accepter cette licence pour utiliser le programme. Elle concerne son partage et sa modification." \
  "OpenAurga est en cours d'exécution. Fermez-le, puis choisissez Réessayer." \
  "OpenAurga nécessite une version 64 bits de Windows." \
  "Raccourci sur le bureau" \
  "Supprimer aussi vos réglages, les appareils enregistrés et les codes d'accès ?"

!insertmacro Language "Italian" \
  "Non è necessario accettare questa licenza per usare il programma. Riguarda la sua condivisione e modifica." \
  "OpenAurga è in esecuzione. Chiudilo, poi scegli Riprova." \
  "OpenAurga richiede una versione di Windows a 64 bit." \
  "Collegamento sul desktop" \
  "Eliminare anche le impostazioni, i dispositivi salvati e i codici di accesso?"

!insertmacro Language "PortugueseBR" \
  "Não é preciso aceitar esta licença para usar o programa. Ela trata de compartilhá-lo e modificá-lo." \
  "O OpenAurga está em execução. Feche-o e escolha Repetir." \
  "O OpenAurga precisa de uma versão de 64 bits do Windows." \
  "Atalho na área de trabalho" \
  "Excluir também suas configurações, os dispositivos salvos e as senhas?"

!insertmacro Language "SimpChinese" \
  "使用本程序无需接受此许可证。它只涉及程序的分享和修改。" \
  "OpenAurga 正在运行。请将其关闭，然后选择“重试”。" \
  "OpenAurga 需要 64 位版本的 Windows。" \
  "桌面快捷方式" \
  "是否同时删除您的设置、已保存的设备和密码？"

!insertmacro Language "TradChinese" \
  "使用本程式不需要接受此授權條款。它只涉及程式的分享與修改。" \
  "OpenAurga 正在執行。請將它關閉，然後選擇「重試」。" \
  "OpenAurga 需要 64 位元版本的 Windows。" \
  "桌面捷徑" \
  "是否一併刪除您的設定、已儲存的裝置和密碼？"

!insertmacro Language "Japanese" \
  "このプログラムを使うために、このライセンスに同意する必要はありません。配布と改変についての条件です。" \
  "OpenAurga が実行中です。終了してから［再試行］を選んでください。" \
  "OpenAurga には 64 ビット版の Windows が必要です。" \
  "デスクトップのショートカット" \
  "設定、保存したデバイス、パスコードも削除しますか？"

!insertmacro Language "Korean" \
  "프로그램을 사용하기 위해 이 라이선스에 동의할 필요는 없습니다. 배포와 수정에 관한 내용입니다." \
  "OpenAurga가 실행 중입니다. 종료한 다음 [다시 시도]를 선택하세요." \
  "OpenAurga에는 64비트 버전의 Windows가 필요합니다." \
  "바탕 화면 바로 가기" \
  "설정, 저장된 기기, 암호도 삭제할까요?"

!insertmacro Language "Arabic" \
  "لا يلزمك قبول هذا الترخيص لاستخدام البرنامج، فهو يخص مشاركته وتعديله." \
  "برنامج OpenAurga قيد التشغيل. أغلقه ثم اختر إعادة المحاولة." \
  "يحتاج OpenAurga إلى إصدار 64 بت من Windows." \
  "اختصار على سطح المكتب" \
  "هل تريد أيضًا حذف إعداداتك والأجهزة المحفوظة ورموز المرور؟"

!insertmacro Language "Russian" \
  "Чтобы пользоваться программой, принимать эту лицензию не нужно. Она касается её распространения и изменения." \
  "OpenAurga запущена. Закройте её и нажмите «Повтор»." \
  "Для OpenAurga нужна 64-разрядная версия Windows." \
  "Ярлык на рабочем столе" \
  "Удалить также настройки, сохранённые устройства и коды доступа?"

!insertmacro Language "Ukrainian" \
  "Щоб користуватися програмою, приймати цю ліцензію не потрібно. Вона стосується її поширення та змінення." \
  "OpenAurga запущено. Закрийте програму й натисніть «Повторити»." \
  "Для OpenAurga потрібна 64-розрядна версія Windows." \
  "Ярлик на робочому столі" \
  "Видалити також налаштування, збережені пристрої та коди доступу?"

!insertmacro Language "Polish" \
  "Aby używać programu, nie trzeba akceptować tej licencji. Dotyczy ona jego udostępniania i zmieniania." \
  "Program OpenAurga jest uruchomiony. Zamknij go i wybierz Ponów próbę." \
  "OpenAurga wymaga 64-bitowej wersji systemu Windows." \
  "Skrót na pulpicie" \
  "Usunąć także ustawienia, zapisane urządzenia i kody dostępu?"

!insertmacro Language "Dutch" \
  "U hoeft deze licentie niet te accepteren om het programma te gebruiken. Ze gaat over het delen en wijzigen ervan." \
  "OpenAurga is actief. Sluit het en kies daarna Opnieuw." \
  "OpenAurga heeft een 64-bits versie van Windows nodig." \
  "Snelkoppeling op het bureaublad" \
  "Ook uw instellingen, opgeslagen apparaten en toegangscodes verwijderen?"

!insertmacro Language "Turkish" \
  "Programı kullanmak için bu lisansı kabul etmeniz gerekmez. Lisans, programın paylaşılması ve değiştirilmesiyle ilgilidir." \
  "OpenAurga çalışıyor. Kapatın ve ardından Yeniden Dene'yi seçin." \
  "OpenAurga, Windows'un 64 bit sürümünü gerektirir." \
  "Masaüstü kısayolu" \
  "Ayarlarınız, kayıtlı cihazlar ve parolalar da silinsin mi?"

!insertmacro Language "Vietnamese" \
  "Bạn không cần chấp nhận giấy phép này để dùng chương trình. Giấy phép nói về việc chia sẻ và sửa đổi chương trình." \
  "OpenAurga đang chạy. Hãy đóng lại rồi chọn Thử lại." \
  "OpenAurga cần phiên bản Windows 64 bit." \
  "Lối tắt trên màn hình nền" \
  "Xóa cả cài đặt, thiết bị đã lưu và mật mã của bạn?"

!insertmacro Language "Indonesian" \
  "Anda tidak perlu menyetujui lisensi ini untuk memakai program. Lisensi ini mengatur cara membagikan dan mengubahnya." \
  "OpenAurga sedang berjalan. Tutup dulu, lalu pilih Coba Lagi." \
  "OpenAurga memerlukan Windows versi 64-bit." \
  "Pintasan desktop" \
  "Hapus juga pengaturan, perangkat tersimpan, dan kode sandi Anda?"

!insertmacro Language "Hindi" \
  "प्रोग्राम इस्तेमाल करने के लिए यह लाइसेंस स्वीकार करना ज़रूरी नहीं है। यह इसे साझा करने और बदलने के बारे में है।" \
  "OpenAurga चल रहा है। उसे बंद करें, फिर “पुनः प्रयास करें” चुनें।" \
  "OpenAurga के लिए Windows का 64-बिट वर्शन चाहिए।" \
  "डेस्कटॉप शॉर्टकट" \
  "क्या आपकी सेटिंग, सेव किए गए डिवाइस और पासकोड भी हटाने हैं?"
