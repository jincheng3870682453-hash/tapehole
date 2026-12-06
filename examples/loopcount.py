def run():
    n = int(input("n = "))
    total = 0
    k = 0
    while k < n:
        total = total + k
        k = k + 1
    print("out =", total)
    return total


if __name__ == "__main__":
    run()
