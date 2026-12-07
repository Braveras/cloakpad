/* Strings of "Local control (CLI/MCP)" (Settings > Expert). Separate file so it does not mix with en.js & co.
   Same rules as the rest (see ui/I18N.md): en is the source, every key in the 8 languages, same {placeholders}. */
I18N.add('es', {
  'ctl.title': 'Control local (CLI y asistentes de IA)',
  'ctl.hint': 'Permite que otros programas de tu cuenta de Windows (la CLI de Cloakpad o un asistente de IA mediante MCP) consulten el estado, activen o desactiven Cloak, cambien la salida, añadan perfiles de la biblioteca y ejecuten el diagnóstico. Solo usa una tubería local de Windows (nada de red) a la que únicamente accede tu usuario; no puede ejecutar programas ni leer archivos, y cada orden queda en el registro. Viene desactivado.',
  'ctl.on': 'Permitir control local (CLI/MCP)',
  'ctl.on.s': 'Mientras esté activado, cualquier programa que se ejecute con tu usuario podrá controlar Cloakpad',
  'ctl.running': 'Escuchando en {pipe}',
  'ctl.off': 'Desactivado: no hay ninguna tubería abierta.',
  'ctl.err': 'No se pudo activar el control local: {err}',
});
I18N.add('en', {
  'ctl.title': 'Local control (CLI and AI assistants)',
  'ctl.hint': 'Lets other programs running as your Windows user (the Cloakpad CLI, or an AI assistant through MCP) read the status, turn Cloak on or off, change the output, add profiles from the library and run the diagnostics. It only uses a local Windows named pipe (no network) that only your user can open; it cannot run programs or read files, and every command is written to the log. Off by default.',
  'ctl.on': 'Allow local control (CLI/MCP)',
  'ctl.on.s': 'While on, any program running as your user can control Cloakpad',
  'ctl.running': 'Listening on {pipe}',
  'ctl.off': 'Off: no pipe is open.',
  'ctl.err': 'Could not turn local control on: {err}',
});
I18N.add('pt', {
  'ctl.title': 'Controle local (CLI e assistentes de IA)',
  'ctl.hint': 'Permite que outros programas da sua conta do Windows (a CLI do Cloakpad ou um assistente de IA via MCP) consultem o estado, ativem ou desativem o Cloak, mudem a saída, adicionem perfis da biblioteca e executem o diagnóstico. Usa apenas um pipe nomeado local do Windows (sem rede) que somente o seu usuário pode abrir; não pode executar programas nem ler arquivos, e cada comando fica no registro. Vem desativado.',
  'ctl.on': 'Permitir controle local (CLI/MCP)',
  'ctl.on.s': 'Enquanto estiver ativado, qualquer programa executado com o seu usuário poderá controlar o Cloakpad',
  'ctl.running': 'Escutando em {pipe}',
  'ctl.off': 'Desativado: nenhum pipe está aberto.',
  'ctl.err': 'Não foi possível ativar o controle local: {err}',
});
I18N.add('fr', {
  'ctl.title': 'Contrôle local (CLI et assistants IA)',
  'ctl.hint': 'Permet à d’autres programmes de votre compte Windows (la CLI de Cloakpad ou un assistant IA via MCP) de lire l’état, d’activer ou désactiver Cloak, de changer la sortie, d’ajouter des profils de la bibliothèque et de lancer le diagnostic. Il n’utilise qu’un canal nommé Windows local (aucun réseau) que seul votre utilisateur peut ouvrir ; il ne peut ni lancer de programmes ni lire de fichiers, et chaque commande est écrite dans le journal. Désactivé par défaut.',
  'ctl.on': 'Autoriser le contrôle local (CLI/MCP)',
  'ctl.on.s': 'Tant que c’est activé, tout programme exécuté sous votre utilisateur peut contrôler Cloakpad',
  'ctl.running': 'À l’écoute sur {pipe}',
  'ctl.off': 'Désactivé : aucun canal n’est ouvert.',
  'ctl.err': 'Impossible d’activer le contrôle local : {err}',
});
I18N.add('de', {
  'ctl.title': 'Lokale Steuerung (CLI und KI-Assistenten)',
  'ctl.hint': 'Erlaubt anderen Programmen deines Windows-Kontos (der Cloakpad-CLI oder einem KI-Assistenten über MCP), den Status abzufragen, Cloak ein- oder auszuschalten, die Ausgabe zu ändern, Profile aus der Bibliothek hinzuzufügen und die Diagnose auszuführen. Es wird nur eine lokale benannte Windows-Pipe verwendet (kein Netzwerk), die nur dein Benutzer öffnen kann; es können keine Programme gestartet und keine Dateien gelesen werden, und jeder Befehl wird im Protokoll festgehalten. Standardmäßig aus.',
  'ctl.on': 'Lokale Steuerung zulassen (CLI/MCP)',
  'ctl.on.s': 'Solange aktiviert, kann jedes Programm, das unter deinem Benutzer läuft, Cloakpad steuern',
  'ctl.running': 'Lauscht auf {pipe}',
  'ctl.off': 'Aus: keine Pipe geöffnet.',
  'ctl.err': 'Lokale Steuerung konnte nicht aktiviert werden: {err}',
});
I18N.add('it', {
  'ctl.title': 'Controllo locale (CLI e assistenti IA)',
  'ctl.hint': 'Permette ad altri programmi del tuo account Windows (la CLI di Cloakpad o un assistente IA tramite MCP) di leggere lo stato, attivare o disattivare Cloak, cambiare l’uscita, aggiungere profili dalla libreria ed eseguire la diagnostica. Usa solo una named pipe locale di Windows (nessuna rete) che solo il tuo utente può aprire; non può eseguire programmi né leggere file, e ogni comando viene scritto nel registro. Disattivato di default.',
  'ctl.on': 'Consenti il controllo locale (CLI/MCP)',
  'ctl.on.s': 'Finché è attivo, qualsiasi programma eseguito con il tuo utente può controllare Cloakpad',
  'ctl.running': 'In ascolto su {pipe}',
  'ctl.off': 'Disattivato: nessuna pipe aperta.',
  'ctl.err': 'Impossibile attivare il controllo locale: {err}',
});
I18N.add('ja', {
  'ctl.title': 'ローカル制御(CLI と AI アシスタント)',
  'ctl.hint': 'お使いの Windows アカウントで動作する他のプログラム(Cloakpad の CLI、または MCP 経由の AI アシスタント)が、状態の取得、Cloak のオン/オフ、出力の変更、ライブラリのプロファイル追加、診断の実行を行えるようにします。使用するのはローカルの Windows 名前付きパイプのみ(ネットワークは使用しません)で、開けるのはあなたのユーザーだけです。プログラムの実行やファイルの読み取りはできず、すべてのコマンドはログに記録されます。初期状態ではオフです。',
  'ctl.on': 'ローカル制御を許可する(CLI/MCP)',
  'ctl.on.s': 'オンの間は、あなたのユーザーで動作する任意のプログラムが Cloakpad を制御できます',
  'ctl.running': '{pipe} で待ち受け中',
  'ctl.off': 'オフ:開いているパイプはありません。',
  'ctl.err': 'ローカル制御をオンにできませんでした:{err}',
});
I18N.add('zh-Hans', {
  'ctl.title': '本地控制(CLI 与 AI 助手)',
  'ctl.hint': '允许以你的 Windows 用户运行的其他程序(Cloakpad 命令行,或通过 MCP 的 AI 助手)读取状态、开启或关闭 Cloak、更改输出、从配置库添加配置文件并运行诊断。它只使用本地的 Windows 命名管道(不联网),只有你的用户可以打开;无法运行程序或读取文件,每条命令都会写入日志。默认关闭。',
  'ctl.on': '允许本地控制(CLI/MCP)',
  'ctl.on.s': '开启期间,以你的用户运行的任何程序都可以控制 Cloakpad',
  'ctl.running': '正在监听 {pipe}',
  'ctl.off': '已关闭:没有打开任何管道。',
  'ctl.err': '无法开启本地控制:{err}',
});
