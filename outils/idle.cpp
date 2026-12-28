// Remplace les réglages d'inactivité, qui demandent toute l'application.
#include "LogitechHIDPP20IdleSettings.h"
LogitechHIDPP20IdleSettings* LogitechHIDPP20IdleSettings::instance(){ static LogitechHIDPP20IdleSettings s; return &s; }
void LogitechHIDPP20IdleSettings::load(){}
