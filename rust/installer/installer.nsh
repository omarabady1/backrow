; The app registers backrow:// links itself when it starts, so removing it takes them away.
!macro customUnInstall
  ${ifNot} ${isUpdated}
    DeleteRegKey HKCU "Software\Classes\backrow"
  ${endIf}
!macroend
