/*
 * monolith-auth: the lock screen's password check on OpenBSD.
 *
 * BSD Auth's login scripts (/usr/libexec/auth) may only be run by the "auth" group, so a screen
 * locker has to be set-group-ID auth to check a password. The shell itself isn't: this helper is,
 * and it does one thing. It reads one line (the password) on its input and asks auth_userokay(3)
 * whether it is the password of the user who RAN it (the real uid, never a name from outside, so
 * it can't be used to try passwords on another account). Exit status 0: right; 1: wrong or failed.
 *
 * Installed by Monolith's installer: cc -O2 -o monolith-auth monolith-auth.c, then
 *   install -o root -g auth -m 2555 monolith-auth /usr/local/libexec/monolith-auth
 *
 * This file is part of Monolith (GPL-3.0-or-later).
 */
#include <sys/types.h>
#include <login_cap.h>
#include <bsd_auth.h>
#include <pwd.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>

int
main(void)
{
	char pass[1024];
	struct passwd *pw;
	size_t n;
	int ok;

	/* only what it needs: its input, the password database, and running the auth scripts */
	if (pledge("stdio rpath proc exec getpw", NULL) == -1)
		return 1;
	if ((pw = getpwuid(getuid())) == NULL)
		return 1;
	if (fgets(pass, sizeof(pass), stdin) == NULL)
		return 1;
	n = strcspn(pass, "\n");
	pass[n] = '\0';
	ok = auth_userokay(pw->pw_name, NULL, "auth-monolith", pass);
	explicit_bzero(pass, sizeof(pass));
	return ok ? 0 : 1;
}
