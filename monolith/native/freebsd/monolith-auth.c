/*
 * monolith-auth: the lock screen's password check on FreeBSD.
 *
 * FreeBSD's pam_unix reads the password hashes from /etc/master.passwd (spwd.db), which only root
 * may read, so a screen locker that runs as you can't check your password (FreeBSD's swaylock is
 * set-user-ID root for that reason). The shell itself isn't: this helper is, and it does one thing.
 * It reads one line (the password) on its input and asks PAM (the "monolith" service, else
 * "login") whether it is the password of the user who RAN it (the real uid, never a name from
 * outside, so it can't be used to try passwords on another account). A wrong one costs two
 * seconds, so it can't be used to guess quickly either. Exit status 0: right; 1: wrong or failed.
 *
 * Once it knows who ran it, it is root in full (its real uid too) and has no environment:
 *  - PAM runs with nothing the caller chose (no variables a module might read);
 *  - the caller can't stop or trace it, so the two seconds can't be cut short to guess faster;
 *  - pam_self ("you are the account you ask for": the first rule of FreeBSD's login service)
 *    can't pass. It did when /etc/pam.d/monolith was missing and "login" was used instead: the
 *    caller IS that account, so any password at all was "right". The fallback is "system" now
 *    (pam_unix, no pam_self), and with the real uid root pam_self would refuse anyway.
 *
 * Installed by Monolith's installer: cc -O2 -o monolith-auth monolith-auth.c -lpam, then
 *   install -o root -g wheel -m 4555 monolith-auth /usr/local/libexec/monolith-auth
 *
 * This file is part of Monolith (GPL-3.0-or-later).
 */
#include <sys/types.h>
#include <security/pam_appl.h>
#include <pwd.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <syslog.h>
#include <unistd.h>

extern char **environ;
static char *no_environment[] = { NULL };
static char pass[1024];

/* PAM's questions: the password for a hidden prompt, nothing else */
static int
converse(int n, const struct pam_message **msg, struct pam_response **resp, void *data)
{
	struct pam_response *r;
	int i;

	(void)data;
	if (n <= 0 || n > 32)
		return PAM_CONV_ERR;
	if ((r = calloc(n, sizeof(*r))) == NULL)
		return PAM_BUF_ERR;
	for (i = 0; i < n; i++) {
		if (msg[i]->msg_style != PAM_PROMPT_ECHO_OFF)
			continue;
		if ((r[i].resp = strdup(pass)) == NULL) {
			while (i-- > 0)
				free(r[i].resp);
			free(r);
			return PAM_BUF_ERR;
		}
	}
	*resp = r;
	return PAM_SUCCESS;
}

int
main(void)
{
	struct pam_conv conv = { converse, NULL };
	pam_handle_t *h = NULL;
	struct passwd *pw;
	const char *service;
	char *name;
	uid_t me;
	size_t n;
	int r;

	me = getuid();
	environ = no_environment;
	if ((pw = getpwuid(me)) == NULL || (name = strdup(pw->pw_name)) == NULL)
		return 1;
	/* root in full from here (see the top of the file) */
	if (setuid(0) != 0 || getuid() != 0)
		return 1;
	signal(SIGINT, SIG_IGN);
	signal(SIGTERM, SIG_IGN);
	signal(SIGHUP, SIG_IGN);
	signal(SIGQUIT, SIG_IGN);
	signal(SIGPIPE, SIG_IGN);
	signal(SIGALRM, SIG_IGN);
	if (fgets(pass, sizeof(pass), stdin) == NULL)
		return 1;
	n = strcspn(pass, "\n");
	pass[n] = '\0';
	service = access("/etc/pam.d/monolith", R_OK) == 0 ? "monolith" : "system";
	r = pam_start(service, name, &conv, &h);
	if (r == PAM_SUCCESS)
		r = pam_authenticate(h, 0);
	if (r == PAM_SUCCESS)
		r = pam_acct_mgmt(h, 0);
	if (h != NULL)
		pam_end(h, r);
	explicit_bzero(pass, sizeof(pass));
	if (r != PAM_SUCCESS) {
		openlog("monolith-auth", LOG_PID, LOG_AUTH);
		syslog(LOG_NOTICE, "wrong password for %s (uid %lu) at the lock screen", name, (unsigned long)me);
		closelog();
		sleep(2);
		return 1;
	}
	return 0;
}
