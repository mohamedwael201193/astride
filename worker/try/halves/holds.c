/*
 * Whether a program finds in its memory what it left there: it writes some of it, sleeps, and reads it back.
 *
 *     holds MIB SECONDS [TIMES]
 *
 * Says "written" once it has, and at the end how many words were other than it wrote them: 0, whatever
 * became of the processor it had run on while it slept. Each time it writes other words.
 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

int main(int count, char **words)
{
	size_t many = (count > 1 ? strtoull(words[1], NULL, 0) : 50) * 1024 * 1024 / sizeof(uint64_t);
	unsigned sleeps = count > 2 ? atoi(words[2]) : 1;
	long times = count > 3 ? atol(words[3]) : 1;
	uint64_t *own = malloc(many * sizeof(uint64_t));

	if (!own)
		return 1;
	for (uint64_t time = 1; time <= times; time++) {
		size_t wrong = 0;

		for (size_t word = 0; word < many; word++)
			own[word] = word * 0x9e3779b97f4a7c15ull + time;
		printf("written\n");
		fflush(stdout);
		sleep(sleeps);
		for (size_t word = 0; word < many; word++)
			wrong += own[word] != word * 0x9e3779b97f4a7c15ull + time;
		printf("%zu words, %zu wrong\n", many, wrong);
		fflush(stdout);
		if (wrong)
			return 2;
	}
	return 0;
}
