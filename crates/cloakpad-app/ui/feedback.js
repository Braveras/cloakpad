/* "Help and feedback": problem report, controller compatibility and logs folder.
   Two parts in a single file (to touch index.html as little as possible):
   1) Dictionaries of the `fb.*` strings in the 8 languages (registered with I18N.add; see I18N.md).
   2) The interface logic, which hooks in when the document is ready (the HTML is in index.html).

   PRIVACY: nothing is sent from here. `feedback_prepare` (Rust) produces a text that is shown IN FULL in a dialog;
   "Copy" puts it on the clipboard and "Open issue on GitHub" opens in the browser a github.com/Braveras/cloakpad
   page with a short summary (the closed list of `open_url` only allows that path). */
I18N.add('es', {
  'fb.title': 'Ayuda y comentarios',
  'fb.hint': 'Cloakpad no tiene telemetría. Solo se conecta si tú lo pides: «Instalar por mí» y, si lo activas (viene desactivado), el aviso de versiones nuevas y su botón Actualizar. Aquí preparas un informe, lo ves completo y decides si lo copias o abres una incidencia en GitHub (en tu navegador).',
  'fb.bug': 'Informar de un problema',
  'fb.compat': 'Informar de compatibilidad de mi mando',
  'fb.logs': 'Abrir carpeta de registros',
  'fb.local': 'El registro de eventos se guarda solo en tu equipo (%APPDATA%\\cloakpad\\logs) y no contiene pulsaciones ni títulos de ventanas.',
  'fb.crash.text': 'Cloakpad se cerró mal la última vez. Si quieres, un informe nos ayuda a corregirlo: tú ves y decides qué se comparte.',
  'fb.report.link': 'Informar de lo ocurrido',
  'fb.d.bug.title': 'Informe de un problema',
  'fb.d.compat.title': 'Compatibilidad de mi mando',
  'fb.d.hint': 'Esto es EXACTAMENTE lo que se copiaría. No se ha enviado nada. Se quitan automáticamente tu nombre de usuario, el del equipo, rutas de tu carpeta personal y correos; léelo igualmente antes de compartirlo.',
  'fb.d.prevaria': 'Vista previa del informe',
  'fb.d.proc': 'Incluir nombres de procesos y perfiles',
  'fb.d.proc.s': 'Por defecto se omiten: pueden revelar qué juegos usas.',
  'fb.d.steps.bug': 'Pulsa «Abrir incidencia en GitHub»: se abre en tu navegador con un resumen corto y el informe completo queda copiado. Pégalo (Ctrl+V) en el campo «Report bundle» y revisa todo antes de enviar.',
  'fb.d.steps.compat': 'Se abrirá en tu navegador la plantilla «New / tested controller» de GitHub con estos datos ya rellenados. Completa lo que falta (qué funciona, capturas) y revisa todo antes de enviar.',
  'fb.copy': 'Copiar al portapapeles',
  'fb.open': 'Abrir incidencia en GitHub',
  'fb.close': 'Cerrar',
  'fb.busy': 'Preparando el informe…',
  'fb.copied': 'Copiado. Pégalo con Ctrl+V donde quieras.',
  'fb.copyman': 'No se pudo copiar solo: el texto está seleccionado, pulsa Ctrl+C.',
  'fb.opened.bug': 'GitHub se abrió en tu navegador y el informe está copiado: pégalo (Ctrl+V) en «Report bundle».',
  'fb.opened.compat': 'GitHub se abrió en tu navegador con los datos rellenados.',
  'fb.nodevice': 'Conecta tu mando para informar de su compatibilidad.',
  'fb.err': 'No se pudo preparar el informe: {e}',
});
I18N.add('en', {
  'fb.title': 'Help and feedback',
  'fb.hint': 'Cloakpad has no telemetry. It only connects when you ask: “Install for me” and, if you turn it on (off by default), the new-version notice and its Update button. Here you prepare a report, see all of it, and decide whether to copy it or open an issue on GitHub (in your browser).',
  'fb.bug': 'Report a problem',
  'fb.compat': 'Report my controller\'s compatibility',
  'fb.logs': 'Open logs folder',
  'fb.local': 'The event log is stored only on your computer (%APPDATA%\\cloakpad\\logs) and contains no key presses or window titles.',
  'fb.crash.text': 'Cloakpad closed badly last time. If you like, a report helps us fix it: you see and decide what gets shared.',
  'fb.report.link': 'Report what happened',
  'fb.d.bug.title': 'Problem report',
  'fb.d.compat.title': 'My controller\'s compatibility',
  'fb.d.hint': 'This is EXACTLY what would be copied. Nothing has been sent. Your user name, computer name, personal folder paths and e-mail addresses are removed automatically; read it anyway before sharing.',
  'fb.d.prevaria': 'Report preview',
  'fb.d.proc': 'Include process and profile names',
  'fb.d.proc.s': 'Omitted by default: they can reveal which games you play.',
  'fb.d.steps.bug': 'Click "Open issue on GitHub": it opens in your browser with a short summary and the full report is copied. Paste it (Ctrl+V) into the "Report bundle" field and review everything before submitting.',
  'fb.d.steps.compat': 'GitHub\'s "New / tested controller" template opens in your browser with these details already filled in. Complete what is missing (what works, screenshots) and review everything before submitting.',
  'fb.copy': 'Copy to clipboard',
  'fb.open': 'Open issue on GitHub',
  'fb.close': 'Close',
  'fb.busy': 'Preparing the report…',
  'fb.copied': 'Copied. Paste it with Ctrl+V wherever you like.',
  'fb.copyman': 'Could not copy automatically: the text is selected, press Ctrl+C.',
  'fb.opened.bug': 'GitHub opened in your browser and the report is copied: paste it (Ctrl+V) into "Report bundle".',
  'fb.opened.compat': 'GitHub opened in your browser with the details filled in.',
  'fb.nodevice': 'Connect your controller to report its compatibility.',
  'fb.err': 'Could not prepare the report: {e}',
});
I18N.add('pt', {
  'fb.title': 'Ajuda e comentários',
  'fb.hint': 'O Cloakpad não tem telemetria. Só se conecta quando você pede: “Instalar para mim” e, se você ativar (vem desativado), o aviso de versões novas e o botão Atualizar. Aqui você prepara um relatório, vê tudo e decide se o copia ou abre uma issue no GitHub (no seu navegador).',
  'fb.bug': 'Relatar um problema',
  'fb.compat': 'Relatar a compatibilidade do meu controle',
  'fb.logs': 'Abrir a pasta de registros',
  'fb.local': 'O registro de eventos fica só no seu computador (%APPDATA%\\cloakpad\\logs) e não contém teclas pressionadas nem títulos de janelas.',
  'fb.crash.text': 'O Cloakpad fechou de forma inesperada da última vez. Se quiser, um relatório nos ajuda a corrigir: você vê e decide o que é compartilhado.',
  'fb.report.link': 'Relatar o que aconteceu',
  'fb.d.bug.title': 'Relatório de um problema',
  'fb.d.compat.title': 'Compatibilidade do meu controle',
  'fb.d.hint': 'Isto é EXATAMENTE o que seria copiado. Nada foi enviado. Seu nome de usuário, o nome do computador, caminhos da sua pasta pessoal e e-mails são removidos automaticamente; leia mesmo assim antes de compartilhar.',
  'fb.d.prevaria': 'Pré-visualização do relatório',
  'fb.d.proc': 'Incluir nomes de processos e perfis',
  'fb.d.proc.s': 'Omitidos por padrão: podem revelar quais jogos você usa.',
  'fb.d.steps.bug': 'Clique em "Abrir issue no GitHub": abre no seu navegador com um resumo curto e o relatório completo fica copiado. Cole (Ctrl+V) no campo "Report bundle" e revise tudo antes de enviar.',
  'fb.d.steps.compat': 'O modelo "New / tested controller" do GitHub abrirá no seu navegador com estes dados já preenchidos. Complete o que falta (o que funciona, capturas de tela) e revise tudo antes de enviar.',
  'fb.copy': 'Copiar para a área de transferência',
  'fb.open': 'Abrir issue no GitHub',
  'fb.close': 'Fechar',
  'fb.busy': 'Preparando o relatório…',
  'fb.copied': 'Copiado. Cole com Ctrl+V onde quiser.',
  'fb.copyman': 'Não foi possível copiar sozinho: o texto está selecionado, pressione Ctrl+C.',
  'fb.opened.bug': 'O GitHub abriu no seu navegador e o relatório está copiado: cole (Ctrl+V) em "Report bundle".',
  'fb.opened.compat': 'O GitHub abriu no seu navegador com os dados preenchidos.',
  'fb.nodevice': 'Conecte seu controle para relatar a compatibilidade dele.',
  'fb.err': 'Não foi possível preparar o relatório: {e}',
});
I18N.add('fr', {
  'fb.title': 'Aide et commentaires',
  'fb.hint': 'Cloakpad n\'a aucune télémétrie. Il ne se connecte que si vous le demandez : « Installer pour moi » et, si vous l\'activez (désactivé par défaut), l\'avis de nouvelle version et son bouton Mettre à jour. Ici vous préparez un rapport, vous le voyez en entier et vous décidez de le copier ou d\'ouvrir un ticket sur GitHub (dans votre navigateur).',
  'fb.bug': 'Signaler un problème',
  'fb.compat': 'Signaler la compatibilité de ma manette',
  'fb.logs': 'Ouvrir le dossier des journaux',
  'fb.local': 'Le journal des événements reste uniquement sur votre ordinateur (%APPDATA%\\cloakpad\\logs) et ne contient ni touches pressées ni titres de fenêtres.',
  'fb.crash.text': 'Cloakpad s\'est mal fermé la dernière fois. Si vous le souhaitez, un rapport nous aide à le corriger : vous voyez et décidez ce qui est partagé.',
  'fb.report.link': 'Signaler ce qui s\'est passé',
  'fb.d.bug.title': 'Rapport de problème',
  'fb.d.compat.title': 'Compatibilité de ma manette',
  'fb.d.hint': 'Voici EXACTEMENT ce qui serait copié. Rien n\'a été envoyé. Votre nom d\'utilisateur, le nom de l\'ordinateur, les chemins de votre dossier personnel et les adresses e-mail sont retirés automatiquement ; relisez quand même avant de partager.',
  'fb.d.prevaria': 'Aperçu du rapport',
  'fb.d.proc': 'Inclure les noms de processus et de profils',
  'fb.d.proc.s': 'Omis par défaut : ils peuvent révéler les jeux que vous utilisez.',
  'fb.d.steps.bug': 'Cliquez sur « Ouvrir un ticket sur GitHub » : il s\'ouvre dans votre navigateur avec un court résumé et le rapport complet est copié. Collez-le (Ctrl+V) dans le champ « Report bundle » et relisez tout avant d\'envoyer.',
  'fb.d.steps.compat': 'Le modèle « New / tested controller » de GitHub s\'ouvrira dans votre navigateur avec ces données déjà remplies. Complétez ce qui manque (ce qui fonctionne, captures d\'écran) et relisez tout avant d\'envoyer.',
  'fb.copy': 'Copier dans le presse-papiers',
  'fb.open': 'Ouvrir un ticket sur GitHub',
  'fb.close': 'Fermer',
  'fb.busy': 'Préparation du rapport…',
  'fb.copied': 'Copié. Collez-le avec Ctrl+V où vous voulez.',
  'fb.copyman': 'Copie automatique impossible : le texte est sélectionné, appuyez sur Ctrl+C.',
  'fb.opened.bug': 'GitHub s\'est ouvert dans votre navigateur et le rapport est copié : collez-le (Ctrl+V) dans « Report bundle ».',
  'fb.opened.compat': 'GitHub s\'est ouvert dans votre navigateur avec les données remplies.',
  'fb.nodevice': 'Connectez votre manette pour signaler sa compatibilité.',
  'fb.err': 'Impossible de préparer le rapport : {e}',
});
I18N.add('de', {
  'fb.title': 'Hilfe und Feedback',
  'fb.hint': 'Cloakpad hat keine Telemetrie. Es verbindet sich nur, wenn du es willst: „Für mich installieren“ und, falls du ihn einschaltest (standardmäßig aus), der Hinweis auf neue Versionen mit der Schaltfläche Aktualisieren. Hier bereitest du einen Bericht vor, siehst ihn vollständig und entscheidest, ob du ihn kopierst oder ein Issue auf GitHub öffnest (in deinem Browser).',
  'fb.bug': 'Problem melden',
  'fb.compat': 'Kompatibilität meines Controllers melden',
  'fb.logs': 'Protokollordner öffnen',
  'fb.local': 'Das Ereignisprotokoll wird nur auf deinem Computer gespeichert (%APPDATA%\\cloakpad\\logs) und enthält weder Tastendrücke noch Fenstertitel.',
  'fb.crash.text': 'Cloakpad wurde beim letzten Mal unerwartet beendet. Wenn du magst, hilft uns ein Bericht bei der Behebung: Du siehst und entscheidest, was geteilt wird.',
  'fb.report.link': 'Melden, was passiert ist',
  'fb.d.bug.title': 'Problembericht',
  'fb.d.compat.title': 'Kompatibilität meines Controllers',
  'fb.d.hint': 'Das ist GENAU das, was kopiert würde. Es wurde nichts gesendet. Dein Benutzername, der Computername, Pfade deines persönlichen Ordners und E-Mail-Adressen werden automatisch entfernt; lies es trotzdem vor dem Teilen durch.',
  'fb.d.prevaria': 'Berichtsvorschau',
  'fb.d.proc': 'Prozess- und Profilnamen einschließen',
  'fb.d.proc.s': 'Standardmäßig weggelassen: Sie können verraten, welche Spiele du nutzt.',
  'fb.d.steps.bug': 'Klicke auf „Issue auf GitHub öffnen“: Es öffnet sich in deinem Browser mit einer kurzen Zusammenfassung, und der vollständige Bericht ist kopiert. Füge ihn (Strg+V) in das Feld „Report bundle“ ein und prüfe alles vor dem Absenden.',
  'fb.d.steps.compat': 'Die GitHub-Vorlage „New / tested controller“ öffnet sich in deinem Browser mit diesen bereits ausgefüllten Angaben. Ergänze, was fehlt (was funktioniert, Screenshots), und prüfe alles vor dem Absenden.',
  'fb.copy': 'In die Zwischenablage kopieren',
  'fb.open': 'Issue auf GitHub öffnen',
  'fb.close': 'Schließen',
  'fb.busy': 'Bericht wird vorbereitet…',
  'fb.copied': 'Kopiert. Füge ihn mit Strg+V ein, wo du willst.',
  'fb.copyman': 'Automatisches Kopieren nicht möglich: Der Text ist markiert, drücke Strg+C.',
  'fb.opened.bug': 'GitHub hat sich in deinem Browser geöffnet und der Bericht ist kopiert: Füge ihn (Strg+V) in „Report bundle“ ein.',
  'fb.opened.compat': 'GitHub hat sich in deinem Browser mit den ausgefüllten Angaben geöffnet.',
  'fb.nodevice': 'Schließe deinen Controller an, um seine Kompatibilität zu melden.',
  'fb.err': 'Bericht konnte nicht vorbereitet werden: {e}',
});
I18N.add('it', {
  'fb.title': 'Aiuto e feedback',
  'fb.hint': 'Cloakpad non ha telemetria. Si connette solo se lo chiedi: «Installa per me» e, se lo attivi (disattivato per impostazione predefinita), l’avviso di nuove versioni e il suo pulsante Aggiorna. Qui prepari un rapporto, lo vedi per intero e decidi se copiarlo o aprire una issue su GitHub (nel tuo browser).',
  'fb.bug': 'Segnala un problema',
  'fb.compat': 'Segnala la compatibilità del mio controller',
  'fb.logs': 'Apri la cartella dei log',
  'fb.local': 'Il registro eventi resta solo sul tuo computer (%APPDATA%\\cloakpad\\logs) e non contiene tasti premuti né titoli di finestre.',
  'fb.crash.text': 'Cloakpad si è chiuso in modo anomalo l\'ultima volta. Se vuoi, un rapporto ci aiuta a correggerlo: tu vedi e decidi cosa viene condiviso.',
  'fb.report.link': 'Segnala cosa è successo',
  'fb.d.bug.title': 'Rapporto su un problema',
  'fb.d.compat.title': 'Compatibilità del mio controller',
  'fb.d.hint': 'Questo è ESATTAMENTE ciò che verrebbe copiato. Non è stato inviato nulla. Nome utente, nome del computer, percorsi della tua cartella personale e indirizzi e-mail vengono rimossi automaticamente; rileggilo comunque prima di condividerlo.',
  'fb.d.prevaria': 'Anteprima del rapporto',
  'fb.d.proc': 'Includi i nomi di processi e profili',
  'fb.d.proc.s': 'Omessi per impostazione predefinita: possono rivelare quali giochi usi.',
  'fb.d.steps.bug': 'Fai clic su «Apri issue su GitHub»: si apre nel browser con un breve riepilogo e il rapporto completo viene copiato. Incollalo (Ctrl+V) nel campo «Report bundle» e rivedi tutto prima di inviare.',
  'fb.d.steps.compat': 'Nel browser si aprirà il modello «New / tested controller» di GitHub con questi dati già compilati. Completa ciò che manca (cosa funziona, schermate) e rivedi tutto prima di inviare.',
  'fb.copy': 'Copia negli appunti',
  'fb.open': 'Apri issue su GitHub',
  'fb.close': 'Chiudi',
  'fb.busy': 'Preparazione del rapporto…',
  'fb.copied': 'Copiato. Incollalo con Ctrl+V dove vuoi.',
  'fb.copyman': 'Impossibile copiare automaticamente: il testo è selezionato, premi Ctrl+C.',
  'fb.opened.bug': 'GitHub si è aperto nel browser e il rapporto è copiato: incollalo (Ctrl+V) in «Report bundle».',
  'fb.opened.compat': 'GitHub si è aperto nel browser con i dati compilati.',
  'fb.nodevice': 'Collega il tuo controller per segnalarne la compatibilità.',
  'fb.err': 'Impossibile preparare il rapporto: {e}',
});
I18N.add('ja', {
  'fb.title': 'ヘルプとフィードバック',
  'fb.hint': 'Cloakpad にはテレメトリがありません。通信するのは、あなたが操作したとき(「自動でインストール」と、オンにした場合のみ新バージョン通知とその「アップデート」ボタン。初期設定はオフ)だけです。ここでレポートを作成し、全文を確認したうえで、コピーするか GitHub で issue を開く(ブラウザーで)かを決められます。',
  'fb.bug': '問題を報告',
  'fb.compat': 'お使いのコントローラーの互換性を報告',
  'fb.logs': 'ログフォルダーを開く',
  'fb.local': 'イベントログはこの PC 内にのみ保存され(%APPDATA%\\cloakpad\\logs)、キー入力やウィンドウのタイトルは含まれません。',
  'fb.crash.text': '前回、Cloakpad が異常終了しました。よろしければ、レポートが修正の助けになります。共有する内容は表示され、あなたが決めます。',
  'fb.report.link': '起きたことを報告',
  'fb.d.bug.title': '問題のレポート',
  'fb.d.compat.title': 'コントローラーの互換性',
  'fb.d.hint': 'コピーされるのは、まさにこの内容です。何も送信されていません。ユーザー名、コンピューター名、個人フォルダーのパス、メールアドレスは自動的に削除されますが、共有する前に必ず目を通してください。',
  'fb.d.prevaria': 'レポートのプレビュー',
  'fb.d.proc': 'プロセス名とプロファイル名を含める',
  'fb.d.proc.s': '既定では省略されます。遊んでいるゲームが分かってしまう可能性があるためです。',
  'fb.d.steps.bug': '「GitHub で issue を開く」を押すと、短い概要付きでブラウザーが開き、完全なレポートがコピーされます。「Report bundle」欄に貼り付け(Ctrl+V)、送信前にすべて確認してください。',
  'fb.d.steps.compat': 'GitHub のテンプレート「New / tested controller」が、これらの内容を入力済みの状態でブラウザーに開きます。足りない部分(動作する機能、スクリーンショット)を補い、送信前にすべて確認してください。',
  'fb.copy': 'クリップボードにコピー',
  'fb.open': 'GitHub で issue を開く',
  'fb.close': '閉じる',
  'fb.busy': 'レポートを準備しています…',
  'fb.copied': 'コピーしました。好きな場所に Ctrl+V で貼り付けてください。',
  'fb.copyman': '自動でコピーできませんでした。テキストを選択済みなので Ctrl+C を押してください。',
  'fb.opened.bug': 'ブラウザーで GitHub が開き、レポートがコピーされました。「Report bundle」に貼り付けてください(Ctrl+V)。',
  'fb.opened.compat': '入力済みの内容で、ブラウザーに GitHub が開きました。',
  'fb.nodevice': '互換性を報告するには、コントローラーを接続してください。',
  'fb.err': 'レポートを準備できませんでした: {e}',
});
I18N.add('zh-Hans', {
  'fb.title': '帮助与反馈',
  'fb.hint': 'Cloakpad 没有遥测。只有在你主动操作时才会联网:“帮我安装”,以及你开启后的新版本提示及其“更新”按钮(默认关闭)。你可以在这里生成报告,查看全文,再决定是复制,还是在 GitHub 上提交 issue(在你的浏览器中)。',
  'fb.bug': '报告问题',
  'fb.compat': '报告我的手柄兼容性',
  'fb.logs': '打开日志文件夹',
  'fb.local': '事件日志只保存在你的电脑上(%APPDATA%\\cloakpad\\logs),不包含按键记录或窗口标题。',
  'fb.crash.text': 'Cloakpad 上次异常退出。如果愿意,一份报告能帮助我们修复:共享什么由你查看并决定。',
  'fb.report.link': '报告发生的情况',
  'fb.d.bug.title': '问题报告',
  'fb.d.compat.title': '我的手柄兼容性',
  'fb.d.hint': '以下正是将被复制的全部内容,尚未发送任何东西。你的用户名、计算机名、个人文件夹路径和电子邮件地址会被自动移除;分享前仍请自行检查一遍。',
  'fb.d.prevaria': '报告预览',
  'fb.d.proc': '包含进程和配置文件名称',
  'fb.d.proc.s': '默认省略:它们可能暴露你玩的游戏。',
  'fb.d.steps.bug': '点击“在 GitHub 上打开 issue”:它会在浏览器中打开并带有简短摘要,完整报告会被复制。请将其粘贴(Ctrl+V)到“Report bundle”字段,并在提交前检查所有内容。',
  'fb.d.steps.compat': '浏览器将打开 GitHub 的“New / tested controller”模板,并已填入这些信息。请补充缺少的内容(哪些功能正常、截图),并在提交前检查所有内容。',
  'fb.copy': '复制到剪贴板',
  'fb.open': '在 GitHub 上打开 issue',
  'fb.close': '关闭',
  'fb.busy': '正在准备报告…',
  'fb.copied': '已复制。可用 Ctrl+V 粘贴到任何地方。',
  'fb.copyman': '无法自动复制:文本已选中,请按 Ctrl+C。',
  'fb.opened.bug': 'GitHub 已在浏览器中打开,报告已复制:请粘贴(Ctrl+V)到“Report bundle”。',
  'fb.opened.compat': 'GitHub 已在浏览器中打开,信息已填好。',
  'fb.nodevice': '请连接你的手柄,以报告其兼容性。',
  'fb.err': '无法准备报告:{e}',
});

document.addEventListener('DOMContentLoaded', () => {
  const T = window.__TAURI__;
  if (!T || !T.core) return; // without Tauri (e.g. opened in a plain browser) there is nothing to do
  const inv = T.core.invoke;
  const $ = (id) => document.getElementById(id);
  const setMsg = (id, fn) => { const el = $(id); el._fn = fn || null; el.textContent = fn ? fn() : ''; }; // _fn: repainted when the language changes
  const errText = (e) => tm(String((e && e.message) || e));

  // ── dialog with the full preview ──
  const dlg = { open: false, kind: '', prepared: null, from: null };
  const INERT = ['.stage', '.actions', '#drawer', '#scrim', '#recbanner', '#crashbanner', '#gear'];
  const setInert = (on) => { for (const q of INERT) { const e = document.querySelector(q); if (e) e.inert = on; } };

  async function prepare() {
    const compat = dlg.kind === 'compat';
    $('fb-open').disabled = $('fb-copy').disabled = true;
    setMsg('fb-msg', () => t('fb.busy'));
    try {
      dlg.prepared = await inv('feedback_prepare', { kind: dlg.kind, includeProcesses: !compat && $('fb-proc').checked });
      $('fb-prev').value = dlg.prepared.preview;
      setMsg('fb-msg', null);
      $('fb-open').disabled = $('fb-copy').disabled = false;
    } catch (e) {
      dlg.prepared = null;
      const raw = String((e && e.message) || e);
      if (raw === 'no-device' && dlg.open) { closeDlg(); setMsg('fbmsg', () => t('fb.nodevice')); toast(t('fb.nodevice'), 'warn'); return; }
      $('fb-prev').value = '';
      setMsg('fb-msg', () => t('fb.err', { e: tm(raw) }));
    }
  }

  async function openDlg(kind) {
    if (dlg.open) return;
    dlg.open = true; dlg.kind = kind; dlg.prepared = null; dlg.from = document.activeElement;
    const compat = kind === 'compat';
    $('fb-proc').checked = false;
    $('fb-procrow').hidden = compat;
    $('fb-prev').value = '';
    $('fb-dtitle').textContent = t(compat ? 'fb.d.compat.title' : 'fb.d.bug.title');
    $('fb-steps').textContent = t(compat ? 'fb.d.steps.compat' : 'fb.d.steps.bug');
    $('fbdialog').hidden = false; setInert(true);
    $('fb-close').focus();
    await prepare();
  }
  function closeDlg() {
    if (!dlg.open) return;
    dlg.open = false;
    $('fbdialog').hidden = true; setInert(false);
    if (dlg.from && dlg.from.focus) dlg.from.focus();
  }

  async function copyPreview() {
    const tx = $('fb-prev');
    if (!tx.value) return false;
    try { await navigator.clipboard.writeText(tx.value); setMsg('fb-msg', () => t('fb.copied')); return true; }
    catch (e) { tx.focus(); tx.select(); setMsg('fb-msg', () => t('fb.copyman')); return false; }
  }

  $('fb-bug').onclick = () => openDlg('bug');
  $('fb-compat').onclick = () => openDlg('compat');
  $('fb-logs').onclick = async () => { try { await inv('open_logs_folder'); setMsg('fbmsg', null); } catch (e) { setMsg('fbmsg', () => errText(e)); } };
  $('fb-proc').onchange = prepare;
  $('fb-copy').onclick = copyPreview;
  $('fb-close').onclick = $('fb-dclose').onclick = closeDlg;
  $('fb-open').onclick = async () => {
    if (!dlg.prepared) return;
    const copied = await copyPreview(); // the full report travels through the clipboard: URLs have a length limit
    try {
      await inv('open_url', { url: dlg.prepared.url });
      if (copied || dlg.kind === 'compat') setMsg('fb-msg', () => t(dlg.kind === 'compat' ? 'fb.opened.compat' : 'fb.opened.bug'));
    } catch (e) { setMsg('fb-msg', () => errText(e)); }
  };
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && dlg.open) { e.preventDefault(); e.stopPropagation(); closeDlg(); }
  }, true);
  I18N.onChange(() => {
    if (!dlg.open) return;
    $('fb-dtitle').textContent = t(dlg.kind === 'compat' ? 'fb.d.compat.title' : 'fb.d.bug.title');
    $('fb-steps').textContent = t(dlg.kind === 'compat' ? 'fb.d.steps.compat' : 'fb.d.steps.bug');
  });

  // ── notice of an unexpected close detected at startup ──
  let crash = false, crashDismissed = false;
  const syncBanner = () => { $('crashbanner').hidden = !crash || crashDismissed || !$('recbanner').hidden; };
  new MutationObserver(syncBanner).observe($('recbanner'), { attributes: true, attributeFilter: ['hidden'] });
  $('crashdismiss').onclick = () => { crashDismissed = true; syncBanner(); };
  $('crashreport').onclick = () => openDlg('crash');
  $('recreport').onclick = () => openDlg('crash');
  inv('feedback_state').then((st) => { crash = !!(st && st.crash); syncBanner(); const v = document.getElementById('appver'); if (v && st && st.version) v.textContent = 'v' + st.version; }).catch(() => {});
});
